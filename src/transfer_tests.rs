// All provider requests in these tests go through an in-memory transport.
use super::*;
use reqwest::{Client, Method};
use rusqlite::params;
use std::{cell::RefCell, rc::Rc};
use url::Url;

fn sqlite() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    engine::init(&db).unwrap();
    db
}

fn fake(mock: impl Fn(Service, Method, &Url, Option<Value>) -> Result<Value> + 'static) -> Api {
    let client = Client::new();
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE tokens(service TEXT PRIMARY KEY,access TEXT,refresh TEXT,expires INTEGER);
        INSERT INTO tokens(service) VALUES('spotify'),('youtube'),('tidal');",
    )
    .unwrap();
    Api {
        auth: auth::Auth::with_db(db, client.clone()).unwrap(),
        client,
        market: "VN".into(),
        mock: Some(Box::new(mock)),
    }
}
fn offline() -> Api {
    fake(|s, m, u, _| panic!("unexpected {s:?} {m} {u}"))
}
fn route(src: Service, target: Service, from: &str, to: &str) -> Route {
    Route {
        source: src,
        target,
        from_id: from.into(),
        to_id: to.into(),
        kind: Kind::Playlist,
        name: "Đường xa".into(),
    }
}
async fn drain(db: &mut Connection, api: &Api) {
    for _ in 0..5000 {
        if !background(db, api).await.unwrap() {
            return;
        }
    }
    panic!("queue did not drain");
}
fn query(u: &Url, k: &str) -> String {
    u.query_pairs()
        .find(|(key, _)| key == k)
        .map(|(_, x)| x.into_owned())
        .unwrap_or_default()
}
fn spotify(id: &str) -> Value {
    json!({"id":id,"name":id,"artists":[{"name":"Mây"}],"type":"track","duration_ms":180000})
}
#[derive(Default)]
struct Catalog {
    lists: std::collections::BTreeMap<String, Vec<String>>,
    likes: Vec<String>,
    searches: Vec<String>,
    scans: usize,
    writes: usize,
}
fn youtube_to_spotify(db: Rc<RefCell<Catalog>>) -> Api {
    fake(move |s, m, u, body| {
        let mut state = db.borrow_mut();
        let path = u.path();
        let v = match (s, m.as_str(), path) {
            (Service::Youtube, "GET", "/youtube/v3/playlists") => {
                state.scans += 1;
                if query(u, "pageToken").is_empty() {
                    json!({"items":[{"id":"one","snippet":{"title":"one"}}],"nextPageToken":"second"})
                } else {
                    assert_eq!(query(u, "pageToken"), "second");
                    json!({"items":[{"id":"one","snippet":{"title":"one"}},{"id":"two","snippet":{"title":"two"}},
                        {"id":"empty","snippet":{"title":"empty"}}]})
                }
            }
            (Service::Youtube, "GET", "/youtube/v3/playlistItems") => {
                let ids = match query(u, "playlistId").as_str() {
                    "one" => vec!["A", "Unknown", "B", "A"],
                    "two" => vec!["C"],
                    "empty" => vec![],
                    other => panic!("{other}"),
                };
                json!({"items":ids.iter().map(|id|json!({"contentDetails":{"videoId":id}})).collect::<Vec<_>>()})
            }
            (Service::Youtube, "GET", "/youtube/v3/videos") => {
                if query(u, "myRating") == "like" {
                    json!({"items":[{"id":"C"},{"id":"D"}]})
                } else {
                    json!({"items":query(u,"id").split(',').map(|id|json!({"id":id,"snippet":{"title":id,
                    "channelTitle":"Mây - Topic"},"contentDetails":{"duration":"PT3M"}})).collect::<Vec<_>>()})
                }
            }
            (Service::Spotify, "GET", "/v1/search") => {
                let term = query(u, "q");
                let id = term.split_whitespace().next().unwrap();
                state.searches.push(id.into());
                if id == "Unknown" {
                    json!({"tracks":{"items":[spotify("other")]}})
                } else {
                    json!({"tracks":{"items":[spotify(id)]}})
                }
            }
            (Service::Spotify, "POST", "/v1/me/playlists") => {
                let body = body.unwrap();
                assert_eq!(body["public"], false);
                let name = body["name"].as_str().unwrap();
                let name = if name == "Đường xa" {
                    "target"
                } else {
                    name
                };
                assert!(
                    state.lists.insert(name.into(), vec![]).is_none(),
                    "created twice"
                );
                json!({"id":name})
            }
            (Service::Spotify, "GET", "/v1/me/tracks") => {
                json!({"items":state.likes.iter().map(|x|json!({"track":spotify(x)})).collect::<Vec<_>>()})
            }
            (Service::Spotify, "PUT", "/v1/me/library") => {
                assert_eq!(query(u, "uris"), "spotify:track:D");
                state.likes.push("D".into());
                Value::Null
            }
            (Service::Spotify, _, p) if p.starts_with("/v1/playlists/") => {
                let id = p.split('/').nth(3).unwrap();
                if m == Method::GET {
                    json!({"items":state.lists[id].iter().map(|x|json!({"item":spotify(x)})).collect::<Vec<_>>()})
                } else {
                    assert_eq!(m, Method::POST);
                    state.writes += 1;
                    for uri in body.unwrap()["uris"].as_array().unwrap() {
                        state.lists.get_mut(id).unwrap().push(
                            uri.as_str()
                                .unwrap()
                                .strip_prefix("spotify:track:")
                                .unwrap()
                                .into(),
                        );
                    }
                    json!({"snapshot_id":"test"})
                }
            }
            _ => panic!("unexpected {s:?} {m} {u}"),
        };
        Ok(v)
    })
}

#[tokio::test]
async fn one_action_imports_every_page_and_likes_preserving_repeats_and_reviewing_only_unknowns() {
    let mut db = sqlite();
    let state = Rc::new(RefCell::new(Catalog {
        likes: vec!["C".into()],
        ..Default::default()
    }));
    let api = youtube_to_spotify(state.clone());
    let cmd = || {
        serde_json::from_value(
            json!({"op":"import_all","source":"youtube","target":"spotify","likes":true}),
        )
        .unwrap()
    };
    let id = run(&mut db, &api, cmd()).await.unwrap()["id"]
        .as_i64()
        .unwrap();
    assert_eq!(run(&mut db, &api, cmd()).await.unwrap()["id"], id);
    assert!(background(&mut db, &api).await.unwrap());
    bulk::control(&mut db, id, "pause").unwrap();
    assert!(!background(&mut db, &api).await.unwrap());
    engine::init(&db).unwrap();
    bulk::control(&mut db, id, "resume").unwrap();
    drain(&mut db, &api).await;
    let summary = bulk::detail(&db, id, 0).unwrap();
    assert_eq!(
        summary["batch"],
        json!({"active":0,"total":4,"done":3,"pending":1,"cancelled":0}),
        "{summary}"
    );
    assert_eq!(state.borrow().scans, 2);
    assert_eq!(state.borrow().lists["one"], ["A", "B", "A"]);
    assert_eq!(state.borrow().lists["two"], ["C"]);
    assert!(state.borrow().lists["empty"].is_empty());
    assert_eq!(state.borrow().likes, ["C", "D"]);
    assert_eq!(state.borrow().searches.len(), 5);
    let queue = bulk::inbox(&db, 0).unwrap();
    assert_eq!(queue["items"].as_array().unwrap().len(), 1);
    let item = &queue["items"][0];
    assert_eq!(item["suggestions"][0]["id"], "other");
    let job = item["id"].as_i64().unwrap();
    assert!(engine::map(&mut db, job, 1, "wrong").is_err());
    run(
        &mut db,
        &api,
        Command::Map {
            id: job,
            seq: 2,
            dest: "fixed".into(),
        },
    )
    .await
    .unwrap();
    drain(&mut db, &api).await;
    assert_eq!(state.borrow().lists["one"], ["A", "B", "A", "fixed"]);
    assert_eq!(bulk::stats(&db, id).unwrap()["done"], 4);
    assert_eq!(bulk::inbox(&db, 0).unwrap()["items"], json!([]));
    assert!(schedule::save(&db, job, 24).is_err());
    assert_eq!(
        run(&mut db, &api, Command::Status { before: None })
            .await
            .unwrap()["jobs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn spotify_export_reuses_exact_ids_without_search_and_writes_100_per_request() {
    let mut db = sqlite();
    let mut csv = String::from("Track Name,Artist Name(s),Track URI\n");
    for i in 0..251 {
        csv.push_str(&format!("Bài {i},Tú,spotify:track:{i:022}\n"));
    }
    let id = library::import(&mut db, "Big", csv.as_bytes()).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let state = Rc::new(RefCell::new(Catalog::default()));
    state.borrow_mut().lists.insert("existing".into(), vec![]);
    let api = youtube_to_spotify(state.clone());
    let job = bulk::add(
        &db,
        &route(Service::File, Service::Spotify, &id, "existing"),
        false,
    )
    .unwrap();
    drain(&mut db, &api).await;
    assert!(state.borrow().searches.is_empty());
    assert_eq!(engine::state(&db, job).unwrap().1, "review");
    assert_eq!(state.borrow().writes, 0);
    engine::approve_batch(&mut db, &[job]).unwrap();
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, job).unwrap().1, "done");
    assert_eq!(state.borrow().lists["existing"].len(), 251);
    assert_eq!(state.borrow().writes, 3);
}
#[tokio::test]
async fn spotify_source_pages_and_liked_tracks_are_independent() {
    let mut db = sqlite();
    let api = fake(|s, m, u, _| {
        assert_eq!((s, m), (Service::Spotify, Method::GET));
        Ok(match u.path() {
            "/v1/me/playlists" => json!({"items":[{"id":"test","name":"Đêm"}]}),
            "/v1/playlists/test/items" if query(u, "offset").is_empty() => {
                json!({"items":[{"item":spotify("A")}],"next":"/v1/playlists/test/items?offset=1"})
            }
            "/v1/playlists/test/items" => {
                json!({"items":[{"track":spotify("B")},{"track":spotify("B")}]})
            }
            "/v1/me/tracks" => json!({"items":[{"track":spotify("C")}]}),
            _ => panic!("{u}"),
        })
    });
    let id = bulk::start(&mut db, Service::Spotify, Service::File, true).unwrap()["id"]
        .as_i64()
        .unwrap();
    api.auth.defer(Service::Spotify, 60).unwrap();
    assert!(background(&mut db, &api).await.unwrap());
    assert!(background(&mut db, &api).await.unwrap());
    assert!(!background(&mut db, &api).await.unwrap());
    assert!(bulk::detail(&db, id, 0).unwrap()["active"]
        .as_bool()
        .unwrap());
    let offline_id = library::import(&mut db, "Local", b"Title\nA\n").unwrap();
    let local = bulk::add(
        &db,
        &route(
            Service::File,
            Service::File,
            offline_id["id"].as_str().unwrap(),
            "",
        ),
        true,
    )
    .unwrap();
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, local).unwrap().1, "done");
    db.execute("UPDATE queue SET due=0", []).unwrap();
    drain(&mut db, &fake(|_, _, _, _| fail("unreachable"))).await;
    assert_eq!(bulk::detail(&db, id, 0).unwrap()["message"], "unreachable");
    bulk::control(&mut db, id, "resume").unwrap();
    let restarted = Api {
        mock: api.mock,
        ..offline()
    };
    drain(&mut db, &restarted).await;
    let v = bulk::detail(&db, id, 0).unwrap();
    assert_eq!(v["batch"]["done"], 2, "{v}");
    assert_eq!(v["jobs"][0]["total"], 1);
    assert_eq!(v["jobs"][0]["route"]["kind"], "likes");
    assert_eq!(v["jobs"][1]["total"], 3);
}

#[tokio::test]
async fn recurring_sync_appends_once_but_never_restores_removed_tracks_or_reorders() {
    let mut db = sqlite();
    let catalog = Rc::new(RefCell::new(Catalog::default()));
    let api = youtube_to_spotify(catalog.clone());
    let id = bulk::add(
        &db,
        &route(Service::Youtube, Service::Spotify, "two", ""),
        true,
    )
    .unwrap();
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, id).unwrap().1, "done");
    let dest = "target";
    assert_eq!(catalog.borrow().lists[dest], ["C"]);
    let sid = schedule::save(&db, id, 6).unwrap()["id"].as_i64().unwrap();
    let orig = api.mock.unwrap();
    let changed = Rc::new(RefCell::new(vec!["C", "A", "A"]));
    let source = changed.clone();
    let api = fake(move |s, m, u, b| {
        if u.path() == "/youtube/v3/playlistItems" {
            return Ok(
                json!({"items":source.borrow().iter().map(|x|json!({"contentDetails":{"videoId":x}})).collect::<Vec<_>>()}),
            );
        }
        orig(s, m, u, b)
    });
    let first = schedule::enqueue(&mut db, Some(sid)).unwrap().unwrap();
    assert!(schedule::enqueue(&mut db, Some(sid)).unwrap().is_none());
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, first).unwrap().1, "done");
    assert_eq!(catalog.borrow().lists[dest], ["C", "A", "A"]);
    let second = schedule::enqueue(&mut db, Some(sid)).unwrap().unwrap();
    drain(&mut db, &api).await;
    assert_eq!(catalog.borrow().writes, 2);
    assert!(engine::state(&db, first).is_err());
    assert_eq!(engine::state(&db, second).unwrap().1, "done");
    catalog.borrow_mut().lists.get_mut(dest).unwrap().pop();
    let truncated = schedule::enqueue(&mut db, Some(sid)).unwrap().unwrap();
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, truncated).unwrap().1, "conflict");
    assert_eq!(catalog.borrow().writes, 2);
    assert!(schedule::enqueue(&mut db, Some(sid)).unwrap().is_none());
    engine::cancel(&mut db, truncated).unwrap();
    assert_eq!(schedule::list(&db).unwrap()[0]["enabled"], false);
    schedule::set_enabled(&mut db, sid, true).unwrap();
    catalog
        .borrow_mut()
        .lists
        .get_mut(dest)
        .unwrap()
        .push("A".into());
    *changed.borrow_mut() = vec!["A", "C", "A"];
    let reordered = schedule::enqueue(&mut db, Some(sid)).unwrap().unwrap();
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, reordered).unwrap().1, "conflict");
    assert_eq!(catalog.borrow().writes, 2);
}

#[tokio::test]
async fn lost_write_is_checked_again_after_restart_and_never_sent_twice() {
    let mut db = sqlite();
    let state = Rc::new(RefCell::new(Catalog::default()));
    let mock = youtube_to_spotify(state.clone()).mock.unwrap();
    let api = fake(move |s, m, u, b| {
        let write = m == Method::POST && u.path().ends_with("/items");
        let result = mock(s, m, u, b);
        if write {
            fail("lost response")
        } else {
            result
        }
    });
    let id = bulk::add(
        &db,
        &route(Service::Youtube, Service::Spotify, "two", ""),
        true,
    )
    .unwrap();
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, id).unwrap().1, "recheck");
    engine::init(&db).unwrap();
    run(&mut db, &api, Command::Resume { id }).await.unwrap();
    drain(&mut db, &api).await;
    assert_eq!(engine::state(&db, id).unwrap().1, "done");
    assert_eq!(state.borrow().writes, 1);
}
#[tokio::test]
async fn interrupted_create_needs_known_playlist_instead_of_a_second_post() {
    let mut db = sqlite();
    let id = bulk::add(
        &db,
        &route(Service::Youtube, Service::Spotify, "two", ""),
        true,
    )
    .unwrap();
    db.execute("UPDATE jobs SET stage='creating' WHERE id=?", [id])
        .unwrap();
    engine::init(&db).unwrap();
    drain(&mut db, &offline()).await;
    assert_eq!(engine::state(&db, id).unwrap().1, "new_unknown");
    assert!(engine::approve_batch(&mut db, &[id]).is_err());
    engine::attach(&db, id, "known").unwrap();
    assert_eq!(engine::state(&db, id).unwrap().0.to_id, "known");
}
#[tokio::test]
async fn one_source_can_be_paused_without_pausing_other_services() {
    let mut db = sqlite();
    let api = fake(|_, _, u, _| {
        assert_eq!(u.path(), "/v1/me/tracks");
        Ok(json!({"items":[{"track":spotify("C")}]}))
    });
    api.auth
        .defer_key("spotify:GET:/v1/me/playlists", 90)
        .unwrap();
    let batch = bulk::start(&mut db, Service::Spotify, Service::File, true).unwrap()["id"]
        .as_i64()
        .unwrap();
    drain(&mut db, &api).await;
    let report = bulk::detail(&db, batch, 0).unwrap();
    assert_eq!(report["active"], false);
    assert_eq!(report["jobs"][0]["stage"], "done");
    assert!(report["message"].as_str().unwrap().contains("hạn mức"));
    assert_eq!(api.auth.remaining(Service::Spotify).unwrap(), 0);
    assert_eq!(api.auth.remaining_key("spotify:GET:/v1/search").unwrap(), 0);
    assert!(api
        .playlists(Service::Spotify, Some("https://example.org/other"))
        .await
        .is_err());
}
#[tokio::test]
async fn tidal_saved_and_owned_lists_and_apple_catalog_id() {
    let api = fake(|s, m, u, body| {
        let v = match (s, m.as_str(), u.path()) {
            (Service::Tidal, "GET", "/v2/playlists") => {
                assert_eq!(query(u, "filter[owners.id]"), "me");
                json!({"data":[{"type":"playlists","id":"mine","attributes":{"name":"Mây"}}]})
            }
            (Service::Tidal, "GET", "/v2/userCollectionPlaylists/me/relationships/items") => {
                json!({"data":[{"type":"playlists","id":"saved"}],"included":[{"type":"playlists","id":"saved","attributes":{"name":"Lưu"}}]})
            }
            (Service::Tidal, "POST", "/v2/playlists") => {
                assert_eq!(
                    body.unwrap()["data"]["attributes"]["accessType"],
                    "UNLISTED"
                );
                json!({"data":{"id":"dest"}})
            }
            (Service::Apple, "GET", "/v1/me/library/playlists/x/tracks") => {
                json!({"data":[{"id":"i.23","attributes":{"name":"Lưu","playParams":{"catalogId":"123"}}}]})
            }
            _ => panic!("unexpected {s:?} {m} {u}"),
        };
        Ok(v)
    });
    let owned = api.playlists(Service::Tidal, None).await.unwrap();
    assert_eq!(owned["items"][0]["name"], "Mây");
    let saved = api
        .playlists(Service::Tidal, owned["next"].as_str())
        .await
        .unwrap();
    assert_eq!(saved["items"][0]["name"], "Lưu");
    assert!(saved["next"].is_null());
    assert_eq!(
        api.new_playlist(Service::Tidal, "Mây").await.unwrap(),
        "dest"
    );
    assert_eq!(
        api.page(Service::Apple, Kind::Playlist, "x", None, true)
            .await
            .unwrap()
            .items[0]
            .id,
        "123"
    );
}
#[test]
fn csv_validation_rolls_back_and_preserves_quoted_unicode() {
    let mut db = sqlite();
    assert!(library::import(&mut db, "x", b"Title,Duration MS\nA,12\nB,NaN\n").is_err());
    assert_eq!(library::playlists(&db, None).unwrap()["items"], json!([]));
    let file = library::import(
        &mut db,
        "x",
        "\u{feff}Track Name,Artist Name(s)\r\n\"Mưa, đêm\",Lê\r\n".as_bytes(),
    )
    .unwrap();
    let page = library::page(&db, file["id"].as_str().unwrap(), None).unwrap();
    assert_eq!(page.items[0].title, "Mưa, đêm");
    assert_eq!(page.items[0].artist, "Lê");
}
#[test]
fn approvals_are_atomic_and_lock_only_the_written_destination() {
    let mut db = sqlite();
    let make = |to: &str| {
        let job = engine::create(&db, &route(Service::Apple, Service::Spotify, "src", to)).unwrap();
        db.execute("UPDATE jobs SET stage='review' WHERE id=?", [job])
            .unwrap();
        for seq in 1..=3 {
            db.execute(
                "INSERT INTO rows VALUES(?,?,'x','{}',?)",
                params![job, seq, if seq == 2 { None } else { Some("A") }],
            )
            .unwrap();
        }
        engine::skip(&db, job, Some(2), false).unwrap();
        job
    };
    let a = make("one");
    let b = make("one");
    let c = make("two");
    assert!(engine::approve_batch(&mut db, &[a, b]).is_err());
    assert_eq!(engine::state(&db, a).unwrap().1, "review");
    engine::approve_batch(&mut db, &[a, c]).unwrap();
    assert_eq!(
        db.query_row("SELECT max(seq) FROM plan WHERE job=?", [a], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[tokio::test]
async fn spotify_to_tidal_shares_one_review_across_playlists_and_liked_songs() {
    let mut db = sqlite();
    let state = Rc::new(RefCell::new(Catalog::default()));
    let stored = state.clone();
    let api = fake(move |service, method, url, body| {
        let mut c = stored.borrow_mut();
        let data = match (service, method.as_str(), url.path()) {
            (Service::Spotify, "GET", "/v1/me/playlists") => {
                json!({"items":[{"name":"Road","id":"p1"},{"name":"Jazz","id":"p2"}]})
            }
            (
                Service::Spotify,
                "GET",
                "/v1/playlists/p1/items" | "/v1/playlists/p2/items" | "/v1/me/tracks",
            ) => {
                let mut hit = spotify("Home");
                hit["external_ids"] = json!({"isrc":"VNABC2500001"});
                json!({"items":[{"track":hit},{"track":spotify("Unclear")}]})
            }
            (Service::Tidal, "GET", "/v2/tracks") => {
                assert_eq!(query(url, "filter[isrc]"), "VNABC2500001");
                c.searches.push("Home".into());
                json!({"data":[{"id":"101","type":"tracks","attributes":{"title":"Home","duration":"PT3M","isrc":"VNABC2500001"}}]})
            }
            (Service::Tidal, "GET", p) if p.starts_with("/v2/searchResults/") => {
                c.searches.push("Unclear".into());
                json!({"included":[]})
            }
            (Service::Tidal, "POST", "/v2/playlists") => {
                let name = body.unwrap()["data"]["attributes"]["name"]
                    .as_str()
                    .unwrap()
                    .to_string();
                assert!(c.lists.insert(name.clone(), vec![]).is_none());
                json!({"data":{"id":name}})
            }
            (Service::Tidal, _, p) if p.ends_with("/relationships/items") => {
                let list = if p.starts_with("/v2/playlists/") {
                    c.lists.get_mut(p.split('/').nth(3).unwrap()).unwrap()
                } else {
                    &mut c.likes
                };
                if method == Method::GET {
                    json!({"data":list.iter().map(|id|json!({"id":id,"type":"tracks"})).collect::<Vec<_>>()})
                } else {
                    for track in body.unwrap()["data"].as_array().unwrap() {
                        list.push(track["id"].as_str().unwrap().into());
                    }
                    Value::Null
                }
            }
            _ => panic!("unexpected {service:?} {method} {url}"),
        };
        Ok(data)
    });
    let id = run(
        &mut db,
        &api,
        Command::ImportAll {
            source: Service::Spotify,
            target: Service::Tidal,
            likes: true,
        },
    )
    .await
    .unwrap()["id"]
        .as_i64()
        .unwrap();
    drain(&mut db, &api).await;
    let pending = bulk::inbox(&db, 0).unwrap();
    assert_eq!(pending["items"].as_array().unwrap().len(), 3);
    assert_eq!(state.borrow().searches.len(), 2);
    assert_eq!(state.borrow().likes, ["101"]);
    let first = &pending["items"][0];
    run(
        &mut db,
        &api,
        Command::Map {
            id: first["id"].as_i64().unwrap(),
            seq: 2,
            dest: "102".into(),
        },
    )
    .await
    .unwrap();
    drain(&mut db, &api).await;
    assert_eq!(bulk::stats(&db, id).unwrap()["done"], 3);
    assert_eq!(state.borrow().likes, ["101", "102"]);
    for name in ["Road", "Jazz"] {
        assert_eq!(state.borrow().lists[name], ["101", "102"]);
    }
}
