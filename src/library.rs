use crate::{model::*, provider::Page};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS imports(id INTEGER PRIMARY KEY, name TEXT NOT NULL, total INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS import_items(playlist INTEGER NOT NULL REFERENCES imports(id), seq INTEGER NOT NULL,
            item TEXT NOT NULL, PRIMARY KEY(playlist,seq));",
    )?;
    Ok(())
}

pub fn import(db: &mut Connection, name: &str, body: &[u8]) -> Result<Value> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 150 {
        return fail("Tên playlist phải có từ 1 đến 150 ký tự.");
    }
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(body);
    let headers = csv
        .headers()
        .map_err(|e| Error(format!("Không đọc được tiêu đề CSV: {e}")))?
        .clone();
    let columns: Vec<_> = headers
        .iter()
        .map(|raw| {
            raw.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .collect();
    let find = |names: &[&str]| columns.iter().position(|c| names.contains(&c.as_str()));
    let title = find(&["title", "track", "trackname", "song", "songname", "name"])
        .ok_or_else(|| Error("Tệp CSV cần cột Title hoặc Track Name.".into()))?;
    let artist = find(&["artist", "artists", "artistname", "artistnames"]);
    let duration = find(&["durationms", "lengthms"]);
    let isrc = find(&["isrc"]);
    let uri = find(&[
        "spotifyuri",
        "trackuri",
        "spotifytrackuri",
        "spotifyurl",
        "trackurl",
    ]);
    let tx = db.transaction()?;
    tx.execute("INSERT INTO imports(name) VALUES(?)", [name])?;
    let id = tx.last_insert_rowid();
    let mut seq = 0i64;
    {
        let mut insert = tx.prepare("INSERT INTO import_items VALUES(?,?,?)")?;
        for (line, result) in csv.records().enumerate() {
            let row = result.map_err(|e| Error(format!("CSV dòng {}: {e}", line + 2)))?;
            let field =
                |index: Option<usize>| index.and_then(|i| row.get(i)).unwrap_or_default().trim();
            let title = field(Some(title));
            let artist = field(artist);
            let isrc = field(isrc);
            let time = field(duration);
            if title.is_empty() && row.iter().all(|field| field.trim().is_empty()) {
                continue;
            }
            if title.is_empty() || title.len() > 600 || artist.len() > 600 || isrc.len() > 32 {
                return fail(&format!(
                    "Kiểm tra tên bài, nghệ sĩ hoặc ISRC ở dòng {}.",
                    line + 2
                ));
            }
            let duration_ms =
                if time.is_empty() {
                    None
                } else {
                    Some(time.parse::<u32>().map_err(|_| {
                        Error(format!("Duration MS phải là số ở dòng {}.", line + 2))
                    })?)
                };
            let digest = Sha256::digest(serde_json::to_vec(&(title, artist, isrc, duration_ms))?);
            // A Spotify export already names the exact recording. Keep that ID
            // available for a round trip even when duration and ISRC are absent.
            let reference = field(uri);
            let spotify = reference
                .strip_prefix("spotify:track:")
                .map(str::to_owned)
                .or_else(|| {
                    if reference.starts_with("https://open.spotify.com/") {
                        crate::links::parse(reference).ok().map(|(_, id)| id)
                    } else {
                        None
                    }
                })
                .filter(|id| id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()));
            let item = Item {
                id: spotify
                    .map(|id| format!("spotify.{id}"))
                    .unwrap_or_else(|| format!("{digest:x}")),
                title: title.into(),
                artist: artist.into(),
                isrc: isrc.into(),
                duration_ms,
            };
            seq += 1;
            insert.execute(params![id, seq, serde_json::to_string(&item)?])?;
        }
    }
    if seq == 0 {
        return fail("Tệp CSV chưa có bài hát.");
    }
    tx.execute("UPDATE imports SET total=? WHERE id=?", params![seq, id])?;
    tx.commit()?;
    Ok(json!({"id":id.to_string(),"name":name,"total":seq}))
}

pub fn playlists(db: &Connection, cursor: Option<&str>) -> Result<Value> {
    let before = cursor
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(i64::MAX);
    let mut stmt =
        db.prepare("SELECT id,name,total FROM imports WHERE id<? ORDER BY id DESC LIMIT 51")?;
    let mut rows = stmt
        .query_map([before], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = rows.len() > 50;
    rows.truncate(50);
    let next = if more {
        rows.last().map(|r| r.0.to_string())
    } else {
        None
    };
    let items: Vec<_> = rows
        .into_iter()
        .map(|(id, name, total)| json!({"id":id.to_string(),"name":name,"total":total}))
        .collect();
    Ok(json!({"items":items,"next":next}))
}

pub fn page(db: &Connection, playlist: &str, cursor: Option<&str>) -> Result<Page> {
    let id = playlist
        .parse::<i64>()
        .map_err(|_| Error("ID playlist CSV không hợp lệ.".into()))?;
    let after = cursor.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM imports WHERE id=?)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return fail("Không tìm thấy playlist CSV.");
    }
    let mut stmt = db.prepare(
        "SELECT seq,item FROM import_items WHERE playlist=? AND seq>? ORDER BY seq LIMIT 101",
    )?;
    let mut rows = stmt
        .query_map(params![id, after], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let more = rows.len() > 100;
    rows.truncate(100);
    let next = if more {
        rows.last().map(|r| r.0.to_string())
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|(_, raw)| serde_json::from_str(&raw))
        .collect::<serde_json::Result<Vec<_>>>()?;
    Ok(Page { items, next })
}
