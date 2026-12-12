use crate::model::*;
use reqwest::{Client, Method};
use seamless_music::{catalog_match, Candidate, Match, PreparedTrack};
use serde_json::{json, Value};
use std::{env, time::Duration};
use url::Url;

#[cfg(test)]
pub type Mock = Box<dyn Fn(Service, Method, &Url, Option<Value>) -> Result<Value>>;
pub struct Api {
    #[cfg(test)]
    pub mock: Option<Mock>,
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
fn number(v: &Value, path: &str) -> Option<u32> {
    v.pointer(path)?.as_u64()?.try_into().ok()
}
fn tidal_resource<'a>(v: &'a Value, y: &'a Value) -> &'a Value {
    v["included"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|x| x["type"] == y["type"] && x["id"] == y["id"])
        })
        .unwrap_or(y)
}
fn tidal_artist(v: &Value, t: &Value) -> String {
    t["relationships"]["artists"]["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|artist| {
            tidal_resource(v, artist)
                .pointer("/attributes/name")?
                .as_str()
        })
        .collect::<Vec<_>>()
        .join(", ")
}
fn quota_key(method: &Method, u: &Url) -> String {
    let path = if u.path().starts_with("/v1/playlists/") {
        "/v1/playlists/{id}/items"
    } else {
        u.path()
    };
    format!("spotify:{method}:{path}")
}
fn spotify_item(t: &Value) -> Item {
    let artist = t["artists"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(|n| n["name"].as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    Item {
        id: if t["type"] == "track" && t["is_playable"] != false {
            txt(t, "/id")
        } else {
            String::new()
        },
        title: txt(t, "/name"),
        artist,
        isrc: txt(t, "/external_ids/isrc"),
        duration_ms: number(t, "/duration_ms"),
    }
}
fn iso_duration(value: &str) -> Option<u32> {
    let mut digits = String::new();
    let mut seconds = 0u32;
    for c in value.strip_prefix("PT")?.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            let factor = match c {
                'H' => 3600,
                'M' => 60,
                'S' => 1,
                _ => return None,
            };
            seconds = seconds.checked_add(digits.parse::<u32>().ok()?.checked_mul(factor)?)?;
            digits.clear();
        }
    }
    if !digits.is_empty() || seconds == 0 {
        return None;
    }
    seconds.checked_mul(1000)
}
fn youtube_item(id: String, title: String, artist: String, duration_ms: Option<u32>) -> Item {
    let artist = artist.strip_suffix(" - Topic").unwrap_or(&artist);
    let title = title
        .strip_prefix(artist)
        .and_then(|s| s.strip_prefix(" - "))
        .unwrap_or(&title);
    Item {
        id,
        title: title.to_owned(),
        artist: artist.to_owned(),
        isrc: String::new(),
        duration_ms,
    }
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
            #[cfg(test)]
            mock: None,
            auth: crate::auth::Auth::new(dir, client.clone())?,
            client,
            market: env::var("MUSIC_MARKET").unwrap_or_else(|_| "VN".into()),
        })
    }
    pub fn creation_blocked(&self, s: Service) -> Result<bool> {
        Ok(s == Service::Spotify && self.auth.remaining_key("spotify:POST:/v1/me/playlists")? > 0)
    }
    async fn request(
        &self,
        s: Service,
        method: Method,
        u: Url,
        body: Option<Value>,
    ) -> Result<Value> {
        self.auth.wait(s)?;
        let quota = quota_key(&method, &u);
        if s == Service::Spotify {
            let wait = self.auth.remaining_key(&quota)?;
            if wait > 0 {
                return fail(&format!(
                    "Spotify đã hết hạn mức cho thao tác này. Tiếp tục sau {wait} giây."
                ));
            }
        }
        #[cfg(test)]
        if let Some(mock) = &self.mock {
            return mock(s, method, &u, body);
        }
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
                    .unwrap_or(60)
                    .max(1);
                if s == Service::Spotify {
                    let error = res.json::<Value>().await.unwrap_or_default();
                    if error["error"]["reason"] == "QUOTA_EXCEEDED"
                        || error["reason"] == "QUOTA_EXCEEDED"
                    {
                        self.auth.defer_key(&quota, wait)?;
                        return fail(&format!(
                            "Spotify đã hết hạn mức cho thao tác này. Tiếp tục sau {wait} giây."
                        ));
                    }
                }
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
            Service::File => unreachable!("file playlists use SQLite"),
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
                let mut params = vec![(
                    "include",
                    if kind == Artists {
                        "items"
                    } else {
                        "items,items.artists"
                    },
                )];
                if kind == Playlist {
                    params.push(("countryCode", self.market.as_str()));
                }
                url(s, &format!("/v2/{path}/relationships/items"), &params)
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
        enrich: bool,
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
                Service::File => unreachable!("file playlists use SQLite"),
                Service::Spotify if kind == Kind::Artists => Item {
                    id: txt(x, "/id"),
                    title: txt(x, "/name"),
                    artist: String::new(),
                    isrc: String::new(),
                    duration_ms: None,
                },
                Service::Spotify => spotify_item(
                    x.get("item")
                        .or_else(|| x.get("track"))
                        .unwrap_or(&Value::Null),
                ),
                Service::Apple => {
                    let cat = &x["relationships"]["catalog"]["data"][0];
                    if kind != Kind::Playlist {
                        let fav = x
                            .pointer("/attributes/inFavorites")
                            .or_else(|| cat.pointer("/attributes/inFavorites"));
                        match fav.and_then(Value::as_bool) { Some(false)=>continue, Some(true)=>(), None=>return fail("Apple thiếu trạng thái yêu thích. Với bài hát, chọn playlist Favorite Songs để chuyển.") }
                    }
                    Item {
                        id: cat["id"]
                            .as_str()
                            .or_else(|| {
                                x.pointer("/attributes/playParams/catalogId")
                                    .and_then(Value::as_str)
                            })
                            .or_else(|| {
                                if x["type"] == "songs" {
                                    x["id"].as_str()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or_default()
                            .to_owned(),
                        title: txt(x, "/attributes/name"),
                        artist: txt(x, "/attributes/artistName"),
                        isrc: txt(cat, "/attributes/isrc"),
                        duration_ms: number(x, "/attributes/durationInMillis")
                            .or_else(|| number(cat, "/attributes/durationInMillis")),
                    }
                }
                Service::Tidal => {
                    let t = tidal_resource(&v, x);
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
                        artist: tidal_artist(&v, t),
                        isrc: txt(t, "/attributes/isrc"),
                        duration_ms: iso_duration(&txt(t, "/attributes/duration")),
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
                    duration_ms: None,
                },
            };
            items.push(item);
        }
        if enrich && s == Service::Youtube && kind != Kind::Artists && !items.is_empty() {
            let details = self
                .youtube_details(items.iter().map(|item| item.id.as_str()))
                .await?;
            for item in &mut items {
                if let Some(track) = details.iter().find(|track| track.id == item.id) {
                    *item = track.clone();
                }
            }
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
    async fn youtube_details<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Result<Vec<Item>> {
        let ids = ids.filter(|id| valid_id(id)).collect::<Vec<_>>().join(",");
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let s = Service::Youtube;
        let v = self
            .request(
                s,
                Method::GET,
                url(
                    s,
                    "/youtube/v3/videos",
                    &[("part", "snippet,contentDetails"), ("id", &ids)],
                ),
                None,
            )
            .await?;
        Ok(v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| {
                youtube_item(
                    txt(x, "/id"),
                    txt(x, "/snippet/title"),
                    txt(x, "/snippet/channelTitle"),
                    iso_duration(&txt(x, "/contentDetails/duration")),
                )
            })
            .collect())
    }
    pub async fn candidates(
        &self,
        target: Service,
        item: &Item,
        isrc_only: bool,
    ) -> Result<Vec<Item>> {
        let code = item.isrc.replace('-', "").to_ascii_uppercase();
        let has_code = code.len() == 12 && code.bytes().all(|b| b.is_ascii_alphanumeric());
        if target == Service::File || (isrc_only && (!has_code || target == Service::Youtube)) {
            return Ok(Vec::new());
        }
        let title = seamless_music::catalog_title(&item.title);
        if !isrc_only && title.trim().is_empty() {
            return Ok(Vec::new());
        }
        let query = format!("{title} {}", item.artist);
        let s = target;
        let u = match s {
            Service::Spotify => {
                let q = if isrc_only {
                    format!("isrc:{code}")
                } else {
                    query
                };
                url(
                    s,
                    "/v1/search",
                    &[
                        ("q", &q),
                        ("type", "track"),
                        ("limit", "10"),
                        ("market", &self.market),
                    ],
                )
            }
            Service::Apple => {
                let catalog = format!("/v1/catalog/{}", self.market.to_lowercase());
                if isrc_only {
                    url(s, &format!("{catalog}/songs"), &[("filter[isrc]", &code)])
                } else {
                    url(
                        s,
                        &format!("{catalog}/search"),
                        &[("term", &query), ("types", "songs"), ("limit", "10")],
                    )
                }
            }
            Service::Tidal if isrc_only => url(
                s,
                "/v2/tracks",
                &[
                    ("filter[isrc]", &code),
                    ("countryCode", &self.market),
                    ("include", "artists"),
                ],
            ),
            Service::Tidal => {
                let mut u = url(
                    s,
                    "/v2/searchResults",
                    &[
                        ("countryCode", &self.market),
                        ("include", "tracks,tracks.artists"),
                    ],
                );
                u.path_segments_mut().unwrap().push(query.trim());
                u
            }
            Service::Youtube => url(
                s,
                "/youtube/v3/search",
                &[
                    ("part", "snippet"),
                    ("type", "video"),
                    ("videoCategoryId", "10"),
                    ("q", &query),
                    ("maxResults", "8"),
                    ("regionCode", &self.market),
                ],
            ),
            Service::File => unreachable!(),
        };
        let v = self.request(s, Method::GET, u, None).await?;
        if s == Service::Youtube {
            return self
                .youtube_details(
                    v["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.pointer("/id/videoId")?.as_str()),
                )
                .await;
        }
        let data = match (s, isrc_only) {
            (Service::Spotify, _) => &v["tracks"]["items"],
            (Service::Apple, false) => &v["results"]["songs"]["data"],
            (Service::Tidal, false) => &v["included"],
            _ => &v["data"],
        };
        Ok(data
            .as_array()
            .into_iter()
            .flatten()
            .take(20)
            .filter_map(|x| {
                let track = match s {
                    Service::Spotify => spotify_item(x),
                    Service::Tidal if x["type"] != "tracks" => return None,
                    Service::Tidal => Item {
                        id: txt(x, "/id"),
                        title: txt(x, "/attributes/title"),
                        isrc: txt(x, "/attributes/isrc"),
                        artist: tidal_artist(&v, x),
                        duration_ms: iso_duration(&txt(x, "/attributes/duration")),
                    },
                    _ => Item {
                        id: txt(x, "/id"),
                        title: txt(x, "/attributes/name"),
                        artist: txt(x, "/attributes/artistName"),
                        isrc: txt(x, "/attributes/isrc"),
                        duration_ms: number(x, "/attributes/durationInMillis"),
                    },
                };
                valid_id(&track.id).then_some(track)
            })
            .collect())
    }
    pub async fn match_item(
        &self,
        target: Service,
        item: &Item,
    ) -> Result<(Option<String>, Vec<Item>)> {
        let source = PreparedTrack::new(item.recording());
        let mut hits = self.candidates(target, item, true).await?;
        let selection = |hits: &[Item]| match catalog_match(
            &source,
            hits.iter().map(|t| Candidate {
                id: &t.id,
                track: t.recording(),
            }),
        ) {
            Match::Found { id, .. } => Some(id.to_owned()),
            _ => None,
        };
        if let Some(id) = selection(&hits) {
            return Ok((Some(id), hits));
        }
        // Conflicting ISRC results remain in the review set when metadata search also finds them.
        for candidate in self.candidates(target, item, false).await? {
            if !hits.iter().any(|t| t.id == candidate.id) {
                hits.push(candidate);
            }
        }
        let selected = selection(&hits);
        Ok((selected, hits))
    }
    pub async fn resolve(&self, target: Service, item: &Item) -> Result<Option<String>> {
        self.match_item(target, item).await.map(|(id, _)| id)
    }
    pub async fn playlists(&self, s: Service, cursor: Option<&str>) -> Result<Value> {
        if s == Service::Tidal {
            // The flat collection contains saved lists. Also scan owned lists and
            // deduplicate by provider ID when they appear in both result sets.
            let saved = cursor.is_some_and(|c| c.starts_with("saved:"));
            let u = match cursor {
                None => url(
                    s,
                    "/v2/playlists",
                    &[("filter[owners.id]", "me"), ("countryCode", &self.market)],
                ),
                Some("saved:") => url(
                    s,
                    "/v2/userCollectionPlaylists/me/relationships/items",
                    &[("collectionView", "FLAT"), ("include", "items")],
                ),
                Some(c) => checked(s, c.strip_prefix("saved:").unwrap_or(c))?,
            };
            let page = self.request(s, Method::GET, u, None).await?;
            let items:Vec<_>=page["data"].as_array().ok_or_else(||Error("TIDAL thiếu danh sách playlist.".into()))?
              .iter().filter(|x|x["type"]=="playlists").map(|x|{
                let t=tidal_resource(&page,x);
                json!({"id":x["id"],"name":txt(t,"/attributes/name"),"total":number(t,"/attributes/numberOfItems")})
              }).collect();
            let next = page["links"]["next"]
                .as_str()
                .or_else(|| page["links"]["next"]["href"].as_str());
            let next = match next {
                Some(n) => Some(format!("{}{n}", if saved { "saved:" } else { "" })),
                None if !saved => Some("saved:".into()),
                None => None,
            };
            return Ok(json!({"items":items,"next":next}));
        }
        let first = match s {
            Service::Spotify => url(s, "/v1/me/playlists", &[("limit", "50")]),
            Service::Apple => url(s, "/v1/me/library/playlists", &[("limit", "50")]),
            Service::Youtube => url(
                s,
                "/youtube/v3/playlists",
                &[
                    ("part", "snippet,contentDetails"),
                    ("mine", "true"),
                    ("maxResults", "50"),
                ],
            ),
            _ => return fail("Dùng liên kết hoặc ID playlist cho dịch vụ này."),
        };
        let u = match cursor {
            Some(c) if s == Service::Youtube => {
                let mut u = first;
                u.query_pairs_mut().append_pair("pageToken", c);
                u
            }
            Some(c) => checked(s, c)?,
            None => first,
        };
        let v = self.request(s, Method::GET, u, None).await?;
        let (path, title, total, next) = match s {
            Service::Spotify => ("/items", "/name", "/items/total", "/next"),
            Service::Apple => (
                "/data",
                "/attributes/name",
                "/attributes/trackCount",
                "/next",
            ),
            _ => (
                "/items",
                "/snippet/title",
                "/contentDetails/itemCount",
                "/nextPageToken",
            ),
        };
        let items: Vec<_> = v
            .pointer(path)
            .and_then(Value::as_array).ok_or_else(||Error("Dịch vụ không trả danh sách playlist.".into()))?
            .iter()
            .filter_map(|x| {
                let id = txt(x, "/id");
                valid_id(&id).then(|| json!({"id":id,"name":txt(x,title),"total":number(x,total).or_else(||number(x,"/tracks/total"))}))
            })
            .collect();
        Ok(json!({"items":items,"next":v.pointer(next).and_then(Value::as_str)}))
    }
    pub async fn new_playlist(&self, s: Service, name: &str) -> Result<String> {
        let (u, body, path) = match s {
            Service::Spotify => (
                url(s, "/v1/me/playlists", &[]),
                json!({"name":name,"public":false}),
                "/id",
            ),
            Service::Apple => (
                url(s, "/v1/me/library/playlists", &[]),
                json!({"attributes":{"name":name}}),
                "/data/0/id",
            ),
            Service::Youtube => (
                url(s, "/youtube/v3/playlists", &[("part", "snippet,status")]),
                json!({"snippet":{"title":name},"status":{"privacyStatus":"private"}}),
                "/id",
            ),
            Service::Tidal => (
                url(s, "/v2/playlists", &[]),
                json!({"data":{"type":"playlists","attributes":{"name":name,"accessType":"UNLISTED"}}}),
                "/data/id",
            ),
            _ => return fail("Hãy tạo playlist đích trong dịch vụ rồi dán liên kết."),
        };
        let v = self.request(s, Method::POST, u, Some(body)).await?;
        let id = txt(&v, path);
        if !valid_id(&id) {
            return fail("Dịch vụ không trả ID playlist. Kiểm tra thư viện trước khi tạo lại.");
        }
        Ok(id)
    }
    pub async fn add(&self, s: Service, kind: Kind, playlist: &str, ids: &[String]) -> Result<()> {
        if ids.is_empty() || ids.iter().any(|id| !valid_id(id)) {
            return fail("Danh sách ID đích không hợp lệ.");
        }
        let id = &ids[0];
        let artists = kind == Kind::Artists;
        let playlist_op = kind == Kind::Playlist;
        let (method, u, body) = match s {
            Service::File => return fail("CSV chỉ dùng làm nguồn."),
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
