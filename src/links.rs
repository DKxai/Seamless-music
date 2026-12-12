// Resolve only links explicitly supplied by the user. Store provider IDs, never media.
use crate::model::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::BTreeMap;
use url::Url;

pub fn parse(input: &str) -> Result<(Service, String)> {
    let u = Url::parse(input.trim())
        .map_err(|_| Error("Hãy dán liên kết HTTPS của một bài hát.".into()))?;
    if u.scheme() != "https"
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return fail("Liên kết dịch vụ không hợp lệ.");
    }
    let path: Vec<_> = u
        .path_segments()
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    let last = path.last().copied().unwrap_or("").to_owned();
    let query = |key: &str| {
        u.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    let result = match u.host_str().unwrap_or("") {
        "open.spotify.com" if path.iter().rev().nth(1) == Some(&"track") => {
            (Service::Spotify, last)
        }
        "music.apple.com" if path.contains(&"album") => {
            (Service::Apple, query("i").unwrap_or_default())
        }
        "music.apple.com" if path.contains(&"song") => (Service::Apple, last),
        "tidal.com" | "www.tidal.com" | "listen.tidal.com"
            if path.iter().rev().nth(1) == Some(&"track") =>
        {
            (Service::Tidal, last)
        }
        "music.youtube.com" | "www.youtube.com" | "youtube.com" if u.path() == "/watch" => {
            (Service::Youtube, query("v").unwrap_or_default())
        }
        "youtu.be" if path.len() == 1 => (Service::Youtube, last),
        _ => return fail("Chọn liên kết bài hát từ Spotify, Apple Music, TIDAL hoặc YouTube."),
    };
    if !valid_id(&result.1) {
        return fail("Liên kết thiếu ID bản thu.");
    }
    Ok(result)
}
pub fn canonical(s: Service, id: &str) -> String {
    match s {
        Service::File => unreachable!("CSV items have no provider URL"),
        Service::Spotify => format!("https://open.spotify.com/track/{id}"),
        Service::Apple => format!("https://music.apple.com/song/{id}"),
        Service::Tidal => format!("https://tidal.com/browse/track/{id}"),
        Service::Youtube => format!("https://music.youtube.com/watch?v={id}"),
    }
}
pub async fn discover(
    db: &Connection,
    client: &reqwest::Client,
    input: &str,
    market: &str,
) -> Result<Value> {
    let (s, id) = parse(input)?;
    let key = format!("{}:{id}:{}", s.name(), market);
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS links(key TEXT PRIMARY KEY,value TEXT,created INTEGER)",
    )?;
    let cached: Option<String> = db
        .query_row(
            "SELECT value FROM links WHERE key=? AND created>unixepoch()-604800",
            [&key],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(v) = cached {
        return Ok(serde_json::from_str(&v)?);
    }
    let res = client
        .get("https://api.song.link/v1-alpha.1/links")
        .query(&[
            ("url", canonical(s, &id)),
            ("userCountry", market.to_owned()),
        ])
        .send()
        .await
        .map_err(|_| Error("Songlink chưa phản hồi. Có thể ghép ID thủ công.".into()))?;
    if !res.status().is_success() {
        return Err(Error(format!(
            "Songlink trả HTTP {}. Có thể ghép ID thủ công.",
            res.status().as_u16()
        )));
    }
    let v: Value = res
        .json()
        .await
        .map_err(|_| Error("Songlink chưa có bản ghép.".into()))?;
    let mut links = BTreeMap::new();
    for (name, service) in [
        ("spotify", Service::Spotify),
        ("appleMusic", Service::Apple),
        ("tidal", Service::Tidal),
        ("youtubeMusic", Service::Youtube),
    ] {
        if let Some(u) = v["linksByPlatform"][name]["url"].as_str() {
            if let Ok((found, dest)) = parse(u) {
                if found == service {
                    links.insert(service.name(), dest);
                }
            }
        }
    }
    links.insert(s.name(), id);
    let e = &v["entitiesByUniqueId"][v["entityUniqueId"].as_str().unwrap_or("")];
    let result = serde_json::json!({"links":links,"title":e["title"].as_str().unwrap_or_default(),"artist":e["artistName"].as_str().unwrap_or_default()});
    db.execute(
        "INSERT OR REPLACE INTO links VALUES(?,?,unixepoch())",
        params![key, result.to_string()],
    )?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn share_links_are_identified_without_tracking_parameters() {
        assert_eq!(
            parse("https://music.apple.com/vn/album/test/123?i=456").unwrap(),
            (Service::Apple, "456".into())
        );
        assert_eq!(
            parse("https://open.spotify.com/intl-vi/track/abc?si=def")
                .unwrap()
                .1,
            "abc"
        );
        assert_eq!(
            parse("https://music.youtube.com/watch?v=x_y&t=14")
                .unwrap()
                .1,
            "x_y"
        );
        assert!(parse("https://open.spotify.com.example.org/track/a").is_err());
        assert!(parse("https://music.apple.com/vn/album/test/123").is_err());
    }
}
