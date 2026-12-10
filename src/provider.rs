use crate::model::*;
use reqwest::{Client, Method};
use serde_json::{json, Value};
use std::{env, time::Duration};
use url::Url;

pub struct Api {
    pub(crate) client: Client,
    pub(crate) market: String,
    pub auth: crate::auth::Auth,
}
pub struct Page {
    pub items: Vec<Item>,
    pub next: Option<String>,
}

fn txt(v: &Value, path: &str) -> String {
    v.pointer(path)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}
fn env_token(key: &str) -> Result<String> {
    env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| Error(format!("Cần cấu hình {key} trên server.")))
}
fn url(s: Service, path: &str, query: &[(&str, &str)]) -> Url {
    let mut u = Url::parse(&format!("{}{path}", s.origin())).expect("fixed provider URL");
    if !query.is_empty() {
        u.query_pairs_mut().extend_pairs(query.iter().copied());
    }
    u
}
fn checked(s: Service, raw: &str) -> Result<Url> {
    let u = Url::parse(s.origin())
        .unwrap()
        .join(raw)
        .map_err(|_| Error("Liên kết phân trang lỗi.".into()))?;
    if u.origin().ascii_serialization() != s.origin()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return fail("Địa chỉ phân trang không thuộc dịch vụ.");
    }
    Ok(u)
}
impl Api {
    pub fn new(dir: &std::path::Path) -> Result<Self> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(18))
            .pool_max_idle_per_host(2)
            .build()
            .unwrap();
        Ok(Self {
            auth: crate::auth::Auth::new(dir, client.clone())?,
            client,
            market: env::var("MUSIC_MARKET").unwrap_or_else(|_| "VN".into()),
        })
    }
    async fn request(
        &self,
        s: Service,
        method: Method,
        u: Url,
        body: Option<Value>,
    ) -> Result<Value> {
        self.auth.wait(s)?;
        let token = self.auth.token(s).await?;
        let mut request = self.client.request(method, u).bearer_auth(token);
        if s == Service::Apple {
            request = request.header("Music-User-Token", env_token("APPLE_USER_TOKEN")?);
        }

        if s == Service::Tidal {
            request = request
                .header("Accept", "application/vnd.api+json")
                .header("Content-Type", "application/vnd.api+json");
        }
        if let Some(b) = body {
            request = request.json(&b);
        }
        let res = request.send().await.map_err(|_| {
            Error("Không nhận được phản hồi. Kiểm tra lại trạng thái trước khi thử tiếp.".into())
        })?;
        let status = res.status();
        if !status.is_success() {
            if status.as_u16() == 429 {
                let wait = res
                    .headers()
                    .get("retry-after")
                    .and_then(|h| h.to_str().ok())
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(60);
                self.auth.defer(s, wait)?;
                return Err(Error(format!(
                    "{} yêu cầu chờ {wait} giây. Tiến độ đã lưu.",
                    s.name()
                )));
            }
            if s == Service::Youtube && status.as_u16() == 403 {
                let v = res.json::<Value>().await.unwrap_or(Value::Null);
                let reason = txt(&v, "/error/errors/0/reason");
                if matches!(
                    reason.as_str(),
                    "quotaExceeded"
                        | "dailyLimitExceeded"
                        | "rateLimitExceeded"
                        | "userRateLimitExceeded"
                ) {
                    let wait = if reason.contains("LimitExceeded") && reason != "dailyLimitExceeded"
                    {
                        60
                    } else {
                        3600
                    };
                    self.auth.defer(s, wait)?;
                    return Err(Error(format!(
                        "YouTube: {reason}. Đã lưu tiến độ, thử lại sau {wait} giây."
                    )));
                }
            }
            return Err(Error(format!(
                "{} trả HTTP {}. Kiểm tra quyền tài khoản và ID bộ sưu tập.",
                s.name(),
                status.as_u16()
            )));
        }
        let bytes = res
            .bytes()
            .await
            .map_err(|_| Error("Phản hồi API bị gián đoạn.".into()))?;
        if bytes.is_empty() {
            Ok(Value::Null)
        } else {
            Ok(serde_json::from_slice(&bytes)?)
        }
    }
    fn first(&self, s: Service, kind: Kind, id: &str) -> Url {
        use Kind::*;
        match s {
            Service::Spotify => match kind {
                Playlist => url(s, &format!("/v1/playlists/{id}/items"), &[("limit", "50")]),
                Likes => url(s, "/v1/me/tracks", &[("limit", "50")]),
                Artists => url(
                    s,
                    "/v1/me/following",
                    &[("type", "artist"), ("limit", "50")],
                ),
            },
            Service::Apple => match kind {
                Playlist => url(
                    s,
                    &format!("/v1/me/library/playlists/{id}/tracks"),
                    &[("include", "catalog")],
                ),
                Likes => url(
                    s,
                    "/v1/me/library/songs",
                    &[("include", "catalog"), ("extend", "inFavorites")],
                ),
                Artists => url(
                    s,
                    "/v1/me/library/artists",
                    &[("include", "catalog"), ("extend", "inFavorites")],
                ),
            },
            Service::Tidal => {
                let path = match kind {
                    Playlist => format!("playlists/{id}"),
                    Likes => "userCollectionTracks/me".into(),
                    Artists => "userCollectionArtists/me".into(),
                };
                url(
                    s,
                    &format!("/v2/{path}/relationships/items"),
                    &[("countryCode", &self.market), ("include", "items")],
                )
            }
            Service::Youtube => match kind {
                Playlist => url(
                    s,
                    "/youtube/v3/playlistItems",
                    &[
                        ("part", "snippet,contentDetails"),
                        ("playlistId", id),
                        ("maxResults", "50"),
                    ],
                ),
                Likes => url(
                    s,
                    "/youtube/v3/videos",
                    &[
                        ("part", "snippet"),
                        ("myRating", "like"),
                        ("maxResults", "50"),
                    ],
                ),
                Artists => url(
                    s,
                    "/youtube/v3/subscriptions",
                    &[("part", "snippet"), ("mine", "true"), ("maxResults", "50")],
                ),
            },
        }
    }
    pub async fn page(
        &self,
        s: Service,
        kind: Kind,
        id: &str,
        cursor: Option<&str>,
    ) -> Result<Page> {
        let first = self.first(s, kind, id);
        let u = match cursor {
            Some(c) => checked(s, c)?,
            None => first.clone(),
        };
        let mut v = self.request(s, Method::GET, u, None).await?;
        if s == Service::Spotify && kind == Kind::Artists {
            v = v["artists"].take();
        }
        let data = if matches!(s, Service::Apple | Service::Tidal) {
            &v["data"]
        } else {
            &v["items"]
        };
        let mut items = Vec::new();
        for x in data
            .as_array()
            .ok_or_else(|| Error("Thiếu danh sách trong phản hồi API.".into()))?
        {
            let item = match s {
                Service::Spotify => {
                    let t = if kind == Kind::Artists {
                        x
                    } else {
                        x.get("item")
                            .or_else(|| x.get("track"))
                            .unwrap_or(&Value::Null)
                    };
                    Item {
                        id: if kind == Kind::Artists || t["type"] == "track" {
                            txt(t, "/id")
                        } else {
                            String::new()
                        },
                        title: txt(t, "/name"),
                        artist: txt(t, "/artists/0/name"),
                        isrc: txt(t, "/external_ids/isrc"),
                    }
                }
                Service::Apple => {
                    let cat = &x["relationships"]["catalog"]["data"][0];
                    if kind != Kind::Playlist {
                        let fav = x
                            .pointer("/attributes/inFavorites")
                            .or_else(|| cat.pointer("/attributes/inFavorites"));
                        match fav.and_then(Value::as_bool) { Some(false)=>continue, Some(true)=>(), None=>return fail("Apple thiếu trạng thái yêu thích. Với bài hát, chọn playlist Favorite Songs để chuyển.") }
                    }
                    Item {
                        id: txt(cat, "/id"),
                        title: txt(x, "/attributes/name"),
                        artist: txt(x, "/attributes/artistName"),
                        isrc: txt(cat, "/attributes/isrc"),
                    }
                }
                Service::Tidal => {
                    let t = v["included"]
                        .as_array()
                        .and_then(|arr| {
                            arr.iter()
                                .find(|e| e["type"] == x["type"] && e["id"] == x["id"])
                        })
                        .unwrap_or(x);
                    let expected = if kind == Kind::Artists {
                        "artists"
                    } else {
                        "tracks"
                    };
                    Item {
                        id: if x["type"] == expected {
                            txt(x, "/id")
                        } else {
                            String::new()
                        },
                        title: txt(
                            t,
                            if kind == Kind::Artists {
                                "/attributes/name"
                            } else {
                                "/attributes/title"
                            },
                        ),
                        artist: String::new(),
                        isrc: txt(t, "/attributes/isrc"),
                    }
                }
                Service::Youtube => Item {
                    id: txt(
                        x,
                        match kind {
                            Kind::Playlist => "/contentDetails/videoId",
                            Kind::Likes => "/id",
                            Kind::Artists => "/snippet/resourceId/channelId",
                        },
                    ),
                    title: txt(x, "/snippet/title"),
                    artist: txt(x, "/snippet/videoOwnerChannelTitle"),
                    isrc: String::new(),
                },
            };
            items.push(item);
        }
        let next = if s == Service::Youtube {
            v["nextPageToken"].as_str().map(|t| {
                let mut u = first;
                u.query_pairs_mut().append_pair("pageToken", t);
                u.to_string()
            })
        } else {
            let link = if s == Service::Tidal {
                &v["links"]["next"]
            } else {
                &v["next"]
            };
            link.as_str()
                .or_else(|| link["href"].as_str())
                .map(|l| checked(s, l).map(|u| u.to_string()))
                .transpose()?
        };
        Ok(Page { items, next })
    }
    pub async fn resolve(&self, target: Service, item: &Item) -> Result<Option<String>> {
        let code = item.isrc.to_ascii_uppercase();
        if code.len() != 12 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Ok(None);
        }
        let u = match target {
            Service::Youtube => return Ok(None),
            Service::Apple => url(
                target,
                &format!("/v1/catalog/{}/songs", self.market.to_lowercase()),
                &[("filter[isrc]", &code)],
            ),
            Service::Spotify => url(
                target,
                "/v1/search",
                &[
                    ("q", &format!("isrc:{code}")),
                    ("type", "track"),
                    ("limit", "10"),
                    ("market", &self.market),
                ],
            ),
            Service::Tidal => url(
                target,
                "/v2/tracks",
                &[("filter[isrc]", &code), ("countryCode", &self.market)],
            ),
        };
        let v = self.request(target, Method::GET, u, None).await?;
        let data = if target == Service::Spotify {
            &v["tracks"]["items"]
        } else {
            &v["data"]
        };
        let arr = data
            .as_array()
            .ok_or_else(|| Error("Thiếu kết quả tìm kiếm.".into()))?;
        let mut hits = arr.iter().filter(|x| {
            txt(
                x,
                if target == Service::Spotify {
                    "/external_ids/isrc"
                } else {
                    "/attributes/isrc"
                },
            )
            .eq_ignore_ascii_case(&code)
        });
        let first = hits
            .next()
            .and_then(|x| x["id"].as_str())
            .filter(|id| valid_id(id));
        Ok(if hits.next().is_none() {
            first.map(str::to_owned)
        } else {
            None
        })
    }
    pub async fn add(&self, s: Service, kind: Kind, playlist: &str, ids: &[String]) -> Result<()> {
        if ids.is_empty() || ids.iter().any(|id| !valid_id(id)) {
            return fail("Danh sách ID đích không hợp lệ.");
        }
        let id = &ids[0];
        let artists = kind == Kind::Artists;
        let playlist_op = kind == Kind::Playlist;
        let (method, u, body) = match s {
            Service::Spotify => {
                let uris: Vec<_> = ids
                    .iter()
                    .map(|id| format!("spotify:{}:{id}", if artists { "artist" } else { "track" }))
                    .collect();
                if playlist_op {
                    (
                        Method::POST,
                        url(s, &format!("/v1/playlists/{playlist}/items"), &[]),
                        Some(json!({"uris":uris})),
                    )
                } else {
                    (
                        Method::PUT,
                        url(s, "/v1/me/library", &[("uris", &uris.join(","))]),
                        None,
                    )
                }
            }
            Service::Apple => {
                if playlist_op {
                    (
                        Method::POST,
                        url(
                            s,
                            &format!("/v1/me/library/playlists/{playlist}/tracks"),
                            &[],
                        ),
                        Some(
                            json!({"data":ids.iter().map(|id|json!({"id":id,"type":"songs"})).collect::<Vec<_>>()}),
                        ),
                    )
                } else {
                    (
                        Method::POST,
                        url(
                            s,
                            "/v1/me/favorites",
                            &[(
                                if artists {
                                    "ids[artists]"
                                } else {
                                    "ids[songs]"
                                },
                                &ids.join(","),
                            )],
                        ),
                        None,
                    )
                }
            }
            Service::Tidal => {
                let path = match kind {
                    Kind::Playlist => format!("playlists/{playlist}"),
                    Kind::Likes => "userCollectionTracks/me".into(),
                    Kind::Artists => "userCollectionArtists/me".into(),
                };
                (
                    Method::POST,
                    url(s, &format!("/v2/{path}/relationships/items"), &[]),
                    Some(
                        json!({"data":ids.iter().map(|id|json!({"id":id,"type":if artists {"artists"} else {"tracks"}})).collect::<Vec<_>>()}),
                    ),
                )
            }
            Service::Youtube => match kind {
                Kind::Playlist => (
                    Method::POST,
                    url(s, "/youtube/v3/playlistItems", &[("part", "snippet")]),
                    Some(
                        json!({"snippet":{"playlistId":playlist,"resourceId":{"kind":"youtube#video","videoId":id}}}),
                    ),
                ),
                Kind::Likes => (
                    Method::POST,
                    url(
                        s,
                        "/youtube/v3/videos/rate",
                        &[("id", id), ("rating", "like")],
                    ),
                    None,
                ),
                Kind::Artists => (
                    Method::POST,
                    url(s, "/youtube/v3/subscriptions", &[("part", "snippet")]),
                    Some(
                        json!({"snippet":{"resourceId":{"kind":"youtube#channel","channelId":id}}}),
                    ),
                ),
            },
        };
        self.request(s, method, u, body).await.map(|_| ())
    }
    pub async fn play_spotify(&self, id: &str, seconds: u32) -> Result<()> {
        if !valid_id(id) {
            return fail("ID bài hát Spotify không hợp lệ.");
        }
        self.request(Service::Spotify,Method::PUT,url(Service::Spotify,"/v1/me/player/play",&[]),
            Some(json!({"uris":[format!("spotify:track:{id}")],"position_ms":u64::from(seconds)*1000}))).await?;
        Ok(())
    }
    pub async fn playing(&self) -> Result<Value> {
        let v = self
            .request(
                Service::Spotify,
                Method::GET,
                url(Service::Spotify, "/v1/me/player/currently-playing", &[]),
                None,
            )
            .await?;
        if v["currently_playing_type"] != "track" {
            return fail("Spotify chưa có phiên phát bài hát.");
        }
        Ok(
            json!({"title":txt(&v,"/item/name"),"artist":txt(&v,"/item/artists/0/name"),"seconds":v["progress_ms"].as_u64().unwrap_or(0)/1000,
            "id":txt(&v,"/item/id"),"isrc":txt(&v,"/item/external_ids/isrc")}),
        )
    }
}
