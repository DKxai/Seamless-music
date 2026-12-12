// One runner advances a durable collection by one page or a bounded batch per call.
use crate::{model::*, provider::Api};
use futures_util::{stream, StreamExt};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-4096;
        CREATE TABLE IF NOT EXISTS jobs(id INTEGER PRIMARY KEY, route TEXT NOT NULL, stage TEXT NOT NULL, cursor TEXT, message TEXT NOT NULL DEFAULT '');
        CREATE TABLE IF NOT EXISTS rows(job INTEGER, seq INTEGER, src TEXT, item TEXT, dest TEXT, PRIMARY KEY(job,seq));
        CREATE INDEX IF NOT EXISTS rows_missing ON rows(job,seq) WHERE dest IS NULL;
        CREATE INDEX IF NOT EXISTS rows_review ON rows(job,(dest IS NOT NULL),seq);
        CREATE TABLE IF NOT EXISTS suggestions(job INTEGER, seq INTEGER, value TEXT NOT NULL, PRIMARY KEY(job,seq));
        CREATE TABLE IF NOT EXISTS queue(job INTEGER PRIMARY KEY, due INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS rows_source ON rows(job,src);
        CREATE TABLE IF NOT EXISTS mappings(source TEXT, target TEXT, kind TEXT, src TEXT, dest TEXT NOT NULL, PRIMARY KEY(source,target,kind,src));
        CREATE TABLE IF NOT EXISTS plan(job INTEGER, seq INTEGER, dest TEXT NOT NULL, PRIMARY KEY(job,seq));
        INSERT INTO plan SELECT job,seq,dest FROM rows WHERE job IN (
          SELECT id FROM jobs WHERE stage IN ('check','apply','recheck','verify','done')
          AND NOT EXISTS(SELECT 1 FROM plan WHERE job=jobs.id)
          AND json_extract(route,'$.target')!='file'
        ) AND dest IS NOT NULL;
        CREATE INDEX IF NOT EXISTS queue_due ON queue(due,job);
        CREATE TABLE IF NOT EXISTS remote(job INTEGER, seq INTEGER, dest TEXT, PRIMARY KEY(job,seq));
        CREATE INDEX IF NOT EXISTS remote_dest ON remote(job,dest);
        CREATE TABLE IF NOT EXISTS pages(job INTEGER, stage TEXT, cursor TEXT, PRIMARY KEY(job,stage,cursor));
        CREATE TABLE IF NOT EXISTS bookmark(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL);
        DELETE FROM queue WHERE job IN (SELECT id FROM jobs WHERE stage IN ('creating','done','empty','cancelled','listed','uncertain','conflict','new_unknown'));
        UPDATE jobs SET stage='new_unknown',message='Kiểm tra xem playlist đã được tạo chưa.' WHERE stage='creating';
        UPDATE jobs SET stage='recheck',cursor=NULL WHERE stage IN ('apply','recheck');
        DELETE FROM remote WHERE job IN (SELECT id FROM jobs WHERE stage='recheck');
        DELETE FROM pages WHERE stage='recheck' AND job IN (SELECT id FROM jobs WHERE stage='recheck');")?;
    crate::bulk::init(db)?;
    crate::library::init(db)?;
    crate::schedule::init(db)?;
    Ok(())
}
fn kind_key(r: &Route) -> &'static str {
    if r.kind == Kind::Artists {
        "artist"
    } else {
        "track"
    }
}
pub fn create(db: &Connection, r: &Route) -> Result<i64> {
    r.validate()?;
    db.execute(
        "INSERT INTO jobs(route,stage) VALUES(?,'read')",
        [serde_json::to_string(r)?],
    )?;
    Ok(db.last_insert_rowid())
}
pub fn state(db: &Connection, id: i64) -> Result<(Route, String, Option<String>)> {
    let (r, s, c): (String, String, Option<String>) = db
        .query_row(
            "SELECT route,stage,cursor FROM jobs WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| Error("Không tìm thấy lần chuyển.".into()))?;
    Ok((serde_json::from_str(&r)?, s, c))
}
fn reset_remote(db: &Connection, id: i64, stage: &str) -> Result<()> {
    db.execute("DELETE FROM remote WHERE job=?", [id])?;
    db.execute(
        "DELETE FROM pages WHERE job=? AND stage=?",
        params![id, stage],
    )?;
    db.execute(
        "UPDATE jobs SET stage=?,cursor=NULL WHERE id=?",
        params![stage, id],
    )?;
    Ok(())
}
pub fn writer_busy(db: &Connection, id: i64, r: &Route) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE id<>?1 AND stage IN ('apply','check','recheck','verify')
         AND json_extract(route,'$.target')=?2 AND json_extract(route,'$.kind')=?3
         AND (?3<>'playlist' OR json_extract(route,'$.to_id')=?4))",
        params![id, r.target.name(), serde_json::to_value(r.kind)?.as_str(), r.to_id], |r| r.get(0),
    )?)
}
pub fn pause(db: &mut Connection, id: i64) -> Result<()> {
    let (_, stage, _) = state(db, id)?;
    let tx = db.transaction()?;
    if matches!(stage.as_str(), "apply" | "check") {
        reset_remote(&tx, id, "check")?;
    }
    tx.execute("DELETE FROM queue WHERE job=?", [id])?;
    tx.commit()?;
    Ok(())
}
pub fn start_apply(db: &Connection, id: i64) -> Result<()> {
    let (route, stage, _) = state(db, id)?;
    if route.target == Service::File {
        return fail("Bản sao CSV không ghi vào tài khoản.");
    }
    if writer_busy(db, id, &route)? {
        return fail("Playlist đích đang được xử lý trong lần chuyển khác.");
    }
    if !matches!(stage.as_str(), "review" | "conflict" | "uncertain") {
        return fail("Chưa thể kiểm tra đích.");
    }
    let missing: i64 = db.query_row(
        "SELECT count(*) FROM rows WHERE job=? AND dest IS NULL",
        [id],
        |r| r.get(0),
    )?;
    if missing > 0 && !crate::bulk::deferred(db, id)? {
        return fail("Còn mục cần ghép thủ công.");
    }
    // Keep the original rows for audit/export. Compact only the write order, including repeats.
    db.execute("DELETE FROM plan WHERE job=?", [id])?;
    let planned = db.execute(
        "INSERT INTO plan
        SELECT r.job,row_number() OVER(ORDER BY d.seq IS NOT NULL,r.seq),r.dest FROM rows r
        LEFT JOIN deferred d ON d.job=r.job AND d.seq=r.seq WHERE r.job=? AND r.dest<>''",
        [id],
    )?;
    if planned == 0
        && !(route.kind == Kind::Playlist
            && route.to_id.is_empty()
            && count(db, "SELECT count(*) FROM rows WHERE job=?", id)? == 0)
    {
        return fail("Chưa chọn bài nào để chuyển.");
    }
    let new = route.kind == Kind::Playlist && route.to_id.is_empty();
    reset_remote(db, id, if new { "create" } else { "check" })?;
    db.execute("UPDATE jobs SET message='' WHERE id=?", [id])?;
    db.execute("INSERT OR REPLACE INTO queue VALUES(?,0)", [id])?;
    Ok(())
}
pub fn approve_batch(db: &mut Connection, ids: &[i64]) -> Result<()> {
    if ids.is_empty() {
        return fail("Chọn ít nhất một lần chuyển.");
    }
    let tx = db.transaction()?;
    for id in ids {
        start_apply(&tx, *id)?;
    }
    tx.commit()?;
    Ok(())
}
pub fn attach(db: &Connection, id: i64, to_id: &str) -> Result<()> {
    let (mut route, stage, _) = state(db, id)?;
    if !matches!(stage.as_str(), "new_unknown" | "conflict")
        || !valid_id(to_id)
        || route.kind != Kind::Playlist
    {
        return fail("Kiểm tra playlist đích trước khi tiếp tục.");
    }
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM schedules WHERE last_job=?)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return fail("Hãy tạo lần chuyển riêng để đổi đích cho lịch này.");
    }
    route.to_id = to_id.into();
    route.validate()?;
    db.execute(
        "UPDATE jobs SET route=?,stage='review',message='' WHERE id=?",
        params![serde_json::to_string(&route)?, id],
    )?;
    Ok(())
}
pub fn skip(db: &Connection, id: i64, seq: Option<i64>, undo: bool) -> Result<()> {
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduled_jobs WHERE job=?)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return fail("Lịch tự động cần ghép đủ các bài.");
    }
    if state(db, id)?.1 != "review" {
        return fail("Chỉ bỏ qua ở bước duyệt.");
    }
    if undo {
        db.execute(
            "UPDATE rows SET dest=NULL WHERE job=?1 AND (?2 IS NULL OR seq=?2) AND dest=''",
            params![id, seq],
        )?;
    } else {
        db.execute(
            "UPDATE rows SET dest='' WHERE job=?1 AND (?2 IS NULL OR seq=?2) AND dest IS NULL",
            params![id, seq],
        )?;
    }
    Ok(())
}
pub fn cancel(db: &mut Connection, id: i64) -> Result<()> {
    let (_, stage, _) = state(db, id)?;
    if matches!(stage.as_str(), "done" | "cancelled") {
        return fail("Lần chuyển đã kết thúc.");
    }
    let tx = db.transaction()?;
    tx.execute("DELETE FROM queue WHERE job=?", [id])?;
    tx.execute(
        "UPDATE jobs SET stage='cancelled',message='' WHERE id=?",
        [id],
    )?;
    tx.execute("UPDATE schedules SET enabled=0 WHERE last_job=?", [id])?;
    tx.commit()?;
    Ok(())
}
pub fn map(db: &mut Connection, id: i64, seq: i64, dest: &str) -> Result<()> {
    if !valid_id(dest) {
        return fail("ID đích không hợp lệ.");
    }
    let (r, stage, _) = state(db, id)?;
    if stage != "review" {
        return fail("Chỉ sửa được ở bước duyệt.");
    }
    if crate::bulk::deferred(db, id)?
        && !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM deferred WHERE job=? AND seq=?)",
            params![id, seq],
            |r| r.get::<_, bool>(0),
        )?
    {
        return fail("Bài này đã được chuyển.");
    }
    let src: String = db.query_row(
        "SELECT src FROM rows WHERE job=? AND seq=?",
        params![id, seq],
        |r| r.get(0),
    )?;
    let tx = db.transaction()?;
    if src.is_empty() {
        tx.execute(
            "UPDATE rows SET dest=? WHERE job=? AND seq=?",
            params![dest, id, seq],
        )?;
    } else {
        tx.execute(
            "INSERT OR REPLACE INTO mappings VALUES(?,?,?,?,?)",
            params![r.source.name(), r.target.name(), kind_key(&r), src, dest],
        )?;
        crate::bulk::share_choice(&tx, id, &src, dest)?;
        tx.execute(
            "UPDATE rows SET dest=? WHERE job=? AND src=?",
            params![dest, id, src],
        )?;
    }
    tx.commit()?;
    Ok(())
}
fn count(db: &Connection, sql: &str, id: i64) -> Result<i64> {
    Ok(db.query_row(sql, [id], |r| r.get(0))?)
}
pub fn summary(db: &Connection, id: i64, offset: i64) -> Result<Value> {
    let (route, stage, _) = state(db, id)?;
    let mut stmt=db.prepare("SELECT r.seq,r.item,r.dest,s.value FROM rows r LEFT JOIN suggestions s ON s.job=r.job AND s.seq=r.seq WHERE r.job=? ORDER BY r.dest IS NOT NULL,r.seq LIMIT 30 OFFSET ?")?;
    let mut rows = Vec::new();
    for row in stmt.query_map(params![id, offset], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })? {
        let (seq, item, dest, suggestions) = row?;
        let suggestions = suggestions
            .as_deref()
            .map(serde_json::from_str::<Vec<Item>>)
            .transpose()?
            .unwrap_or_default();
        rows.push(json!({"seq":seq,"item":serde_json::from_str::<Item>(&item)?,"dest":dest,"suggestions":suggestions}));
    }
    let file = route.target == Service::File;
    Ok(json!({"id":id,"route":route,"stage":stage,
        "batch_id":db.query_row("SELECT batch FROM members WHERE job=?",[id],|r|r.get::<_,i64>(0)).optional()?,
        "automatic":crate::bulk::automatic(db,id)?,
        "deferred":crate::bulk::deferred(db,id)?,
        "written":count(db,"SELECT count(*) FROM plan WHERE job=?",id)?,
        "due":db.query_row("SELECT due FROM queue WHERE job=?",[id],|r|r.get::<_,i64>(0)).optional()?,
        "scheduled":count(db,"SELECT count(*) FROM schedules WHERE last_job=?",id)?!=0,
        "skipped":count(db,"SELECT count(*) FROM rows WHERE job=? AND dest=''",id)?,"active":count(db,"SELECT count(*) FROM queue WHERE job=?",id)?!=0,"message":db.query_row("SELECT message FROM jobs WHERE id=?",[id],|r|r.get::<_,String>(0))?,"total":count(db,"SELECT count(*) FROM rows WHERE job=?",id)?,
        "scanned":if stage=="match" {count(db,"SELECT coalesce(CAST(cursor AS INTEGER),0) FROM jobs WHERE id=?",id)?} else if stage=="read" {0} else {count(db,"SELECT count(*) FROM rows WHERE job=?",id)?},
        "missing":if file {0} else {count(db,"SELECT count(*) FROM rows WHERE job=? AND dest IS NULL",id)?},
        "remote":count(db,"SELECT count(*) FROM remote WHERE job=?",id)?,"rows":rows}))
}
pub fn export(db: &Connection, id: i64, after: i64) -> Result<Value> {
    let (route, stage, _) = state(db, id)?;
    if stage == "read" || route.kind == Kind::Artists {
        return fail("Chưa có danh sách bài đầy đủ.");
    }
    let mut stmt =
        db.prepare("SELECT seq,item FROM rows WHERE job=? AND seq>? ORDER BY seq LIMIT 501")?;
    let mut rows = stmt.query(params![id, after])?;
    let mut items = Vec::new();
    let mut cursor = None;
    while let Some(row) = rows.next()? {
        if items.len() == 500 {
            return Ok(json!({"items":items,"next":cursor}));
        }
        cursor = Some(row.get::<_, i64>(0)?);
        items.push(serde_json::from_str::<Item>(&row.get::<_, String>(1)?)?);
    }
    Ok(json!({"items":items,"next":null}))
}
fn pending(db: &Connection, id: i64, ordered: bool) -> Result<Option<(i64, String)>> {
    let sql = if ordered {
        "SELECT seq,dest FROM plan WHERE job=?1 AND seq>(SELECT coalesce(max(seq),0) FROM remote WHERE job=?1) ORDER BY seq LIMIT 1"
    } else {
        "SELECT seq,dest FROM plan WHERE job=?1 AND NOT EXISTS(SELECT 1 FROM remote WHERE job=?1 AND remote.dest=plan.dest) ORDER BY seq LIMIT 1"
    };
    Ok(db
        .query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}
pub fn prefix_ok(db: &Connection, id: i64) -> Result<bool> {
    Ok(count(db,"SELECT count(*) FROM remote d LEFT JOIN plan r ON r.job=d.job AND r.seq=d.seq WHERE d.job=? AND (r.dest IS NULL OR r.dest!=d.dest)",id)?==0)
}
pub async fn step(db: &mut Connection, api: &Api, id: i64) -> Result<()> {
    let (r, stage, cursor) = state(db, id)?;
    let ordered = r.kind == Kind::Playlist;
    match stage.as_str() {
        "review" => return Ok(()),
        "scan" => return crate::bulk::scan(db, api, id, r, cursor).await,
        "create" => {
            // A timeout or process crash can mean the provider created it. Never repeat blindly.
            api.auth.wait(r.target)?;
            db.execute("UPDATE jobs SET stage='creating' WHERE id=?", [id])?;
            match api.new_playlist(r.target, &r.name).await {
                Ok(to_id) => {
                    let updated = Route { to_id, ..r };
                    db.execute(
                        "UPDATE jobs SET route=?,stage='check' WHERE id=?",
                        params![serde_json::to_string(&updated)?, id],
                    )?;
                }
                Err(e) => {
                    let stage =
                        if api.auth.remaining(r.target)? > 0 || api.creation_blocked(r.target)? {
                            "create"
                        } else {
                            "new_unknown"
                        };
                    db.execute("UPDATE jobs SET stage=? WHERE id=?", params![stage, id])?;
                    return Err(e);
                }
            }
        }
        "read" | "check" | "verify" | "recheck" => {
            let source = stage == "read";
            let (service, collection) = if source {
                (r.source, &r.from_id)
            } else {
                (r.target, &r.to_id)
            };
            let page = if service == Service::File {
                crate::library::page(db, collection, cursor.as_deref())?
            } else {
                api.page(service, r.kind, collection, cursor.as_deref(), source)
                    .await?
            };
            let tx = db.transaction()?;
            if let Some(c) = &page.next {
                if tx.execute(
                    "INSERT OR IGNORE INTO pages VALUES(?,?,?)",
                    params![id, stage, c],
                )? == 0
                {
                    return fail("Dịch vụ trả vòng lặp phân trang.");
                }
            }
            let mut seq = if source {
                count(&tx, "SELECT coalesce(max(seq),0) FROM rows WHERE job=?", id)?
            } else {
                count(
                    &tx,
                    "SELECT coalesce(max(seq),0) FROM remote WHERE job=?",
                    id,
                )?
            };
            for item in page.items {
                seq += 1;
                if source {
                    tx.execute(
                        "INSERT INTO rows VALUES(?,?,?,?,NULL)",
                        params![id, seq, item.id, serde_json::to_string(&item)?],
                    )?;
                } else {
                    tx.execute(
                        "INSERT INTO remote VALUES(?,?,?)",
                        params![id, seq, item.id],
                    )?;
                }
            }
            let next_stage = if page.next.is_some() {
                stage.as_str()
            } else if source && r.target == Service::File {
                "done"
            } else if source {
                "match"
            } else if ordered && (!prefix_ok(&tx, id)? || !crate::schedule::safe_prefix(&tx, id)?) {
                "conflict"
            } else if pending(&tx, id, ordered)?.is_none() {
                if count(
                    &tx,
                    "SELECT count(*) FROM rows WHERE job=? AND dest IS NULL",
                    id,
                )? > 0
                {
                    "review"
                } else {
                    "done"
                }
            } else if stage == "verify" || stage == "recheck" {
                "uncertain"
            } else {
                "apply"
            };
            tx.execute(
                "UPDATE jobs SET stage=?,cursor=? WHERE id=?",
                params![next_stage, page.next, id],
            )?;
            if next_stage == "done" {
                crate::schedule::complete(&tx, id)?;
            }
            tx.commit()?;
        }
        "match" => {
            let last = cursor.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
            let mut stmt = db
                .prepare("SELECT seq,item FROM rows WHERE job=? AND seq>? ORDER BY seq LIMIT 16")?;
            let batch = stmt
                .query_map(params![id, last], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(stmt);
            let group: Option<i64> = db
                .query_row("SELECT batch FROM members WHERE job=?", [id], |r| r.get(0))
                .optional()?;
            let mut known = HashMap::new();
            let mut pending = Vec::new();
            let mut seen = HashSet::new();
            let mut items = Vec::with_capacity(batch.len());
            for (seq, raw) in &batch {
                let item: Item = serde_json::from_str(raw)?;
                let identity = if item.id.is_empty() {
                    format!(":{seq}")
                } else {
                    item.id.clone()
                };
                if seen.insert(identity.clone()) {
                    let mut prior: Option<String> = if item.id.is_empty() {
                        None
                    } else {
                        db.query_row("SELECT dest FROM mappings WHERE source=? AND target=? AND kind=? AND src=?",
                            params![r.source.name(),r.target.name(),kind_key(&r),item.id],|row|row.get(0)).optional()?
                    };
                    if r.source == Service::File && r.target == Service::Spotify && prior.is_none()
                    {
                        prior = item
                            .id
                            .strip_prefix("spotify.")
                            .filter(|s| valid_id(s))
                            .map(str::to_owned);
                    }
                    let previous: Option<String> = if let Some(batch_id) =
                        group.filter(|_| prior.is_none() && !item.id.is_empty())
                    {
                        db.query_row("SELECT coalesce(s.value,'[]') FROM misses m LEFT JOIN suggestions s ON s.job=m.job AND s.seq=m.seq WHERE m.batch=? AND m.src=?",
                            params![batch_id,item.id],|r|r.get(0)).optional()?
                    } else {
                        None
                    };
                    if let Some(raw) = previous {
                        known.insert(identity.clone(), (None, serde_json::from_str(&raw)?));
                    } else if prior.is_some() || r.kind == Kind::Artists || item.title.is_empty() {
                        known.insert(identity.clone(), (prior, Vec::new()));
                    } else {
                        pending.push((identity.clone(), item.clone()));
                    }
                }
                items.push((*seq, identity, item.id));
            }
            let parallelism = if r.target == Service::Youtube { 2 } else { 6 };
            let results: HashMap<_, _> = stream::iter(pending)
                .map(|(key, item)| async move { (key, api.match_item(r.target, &item).await) })
                .buffer_unordered(parallelism)
                .collect()
                .await;
            let tx = db.transaction()?;
            // Preserve successes that arrived after a failed lookup. On resume
            // the cursor stays before the gap and the mapping cache fills the rest.
            let mut failure = None;
            let mut through = last;
            for (seq, identity, src) in items {
                let result = if let Some(known) = known.get(&identity) {
                    known
                } else {
                    match &results[&identity] {
                        Ok(hit) => hit,
                        Err(err) => {
                            failure = Some(Error(err.0.clone()));
                            continue;
                        }
                    }
                };
                let (dest, candidates) = result;
                if let Some(d) = dest.as_deref() {
                    if !src.is_empty() {
                        tx.execute(
                            "INSERT OR IGNORE INTO mappings VALUES(?,?,?,?,?)",
                            params![r.source.name(), r.target.name(), kind_key(&r), src, d],
                        )?;
                    }
                } else if !candidates.is_empty() {
                    tx.execute(
                        "INSERT OR REPLACE INTO suggestions VALUES(?,?,?)",
                        params![id, seq, serde_json::to_string(candidates)?],
                    )?;
                }
                if let Some(batch_id) = group.filter(|_| dest.is_none() && !src.is_empty()) {
                    tx.execute(
                        "INSERT OR IGNORE INTO misses VALUES(?,?,?,?)",
                        params![batch_id, src, id, seq],
                    )?;
                }
                tx.execute(
                    "UPDATE rows SET dest=? WHERE job=? AND seq=?",
                    params![dest, id, seq],
                )?;
                if failure.is_none() {
                    through = seq;
                }
            }
            tx.execute(
                "UPDATE jobs SET cursor=? WHERE id=?",
                params![through.to_string(), id],
            )?;
            tx.commit()?;
            if let Some(err) = failure {
                return Err(err);
            }
            if batch.len() < 16 {
                db.execute(
                    "UPDATE jobs SET stage='review',cursor=NULL WHERE id=?",
                    [id],
                )?;
            }
        }
        "apply" => {
            let limit = match (r.target, r.kind) {
                (Service::Youtube, _) => 1,
                (Service::Spotify, Kind::Playlist) => 100,
                (Service::Tidal, Kind::Playlist) => 50,
                _ => 25,
            };
            // Read only the next bounded batch. A playlist keeps repeated occurrences.
            let lower = cursor.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
            let sql = if ordered {
                "SELECT seq,dest FROM plan WHERE job=?1 AND seq>(SELECT coalesce(max(seq),0) FROM remote WHERE job=?1) ORDER BY seq LIMIT ?2"
            } else {
                "SELECT seq,dest FROM plan WHERE job=?1 AND NOT EXISTS(SELECT 1 FROM remote WHERE job=?1 AND remote.dest=plan.dest) AND seq>?3 ORDER BY seq LIMIT ?2"
            };
            let pairs = {
                let mut stmt = db.prepare(sql)?;
                let mut q = if ordered {
                    stmt.query(params![id, limit])?
                } else {
                    stmt.query(params![id, limit, lower])?
                };
                let mut pairs = Vec::new();
                while let Some(row) = q.next()? {
                    pairs.push((row.get::<_, i64>(0)?, row.get::<_, String>(1)?));
                }
                pairs
            };
            if pairs.is_empty() {
                let tx = db.transaction()?;
                reset_remote(&tx, id, "verify")?;
                tx.commit()?;
                return Ok(());
            }
            let mut ids: Vec<String> = pairs.iter().map(|(_, s)| s.clone()).collect();
            if !ordered {
                ids.sort();
                ids.dedup();
            }
            db.execute(
                "UPDATE jobs SET stage='recheck',cursor=NULL WHERE id=?",
                [id],
            )?;
            if let Err(e) = api.add(r.target, r.kind, &r.to_id, &ids).await {
                let tx = db.transaction()?;
                reset_remote(
                    &tx,
                    id,
                    if api.auth.wait(r.target).is_err() {
                        "check"
                    } else {
                        "recheck"
                    },
                )?;
                tx.commit()?;
                return Err(e);
            }
            let tx = db.transaction()?;
            let mut idx = count(
                &tx,
                "SELECT coalesce(max(seq),0) FROM remote WHERE job=?",
                id,
            )?;
            for dest in ids {
                idx += 1;
                tx.execute("INSERT INTO remote VALUES(?,?,?)", params![id, idx, dest])?;
            }
            tx.execute(
                "UPDATE jobs SET stage='apply',cursor=? WHERE id=?",
                params![pairs.last().unwrap().0.to_string(), id],
            )?;
            tx.commit()?;
        }
        _ => return fail("Lần chuyển đang chờ duyệt hoặc đã kết thúc."),
    }
    Ok(())
}
