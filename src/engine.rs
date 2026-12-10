// One runner advances a durable collection by one page or a bounded batch per call.
use crate::{model::*, provider::Api};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-4096;
        CREATE TABLE IF NOT EXISTS jobs(id INTEGER PRIMARY KEY, route TEXT NOT NULL, stage TEXT NOT NULL, cursor TEXT, message TEXT NOT NULL DEFAULT '');
        CREATE TABLE IF NOT EXISTS rows(job INTEGER, seq INTEGER, src TEXT, item TEXT, dest TEXT, PRIMARY KEY(job,seq));
        CREATE INDEX IF NOT EXISTS rows_missing ON rows(job,seq) WHERE dest IS NULL;
        CREATE INDEX IF NOT EXISTS rows_review ON rows(job,(dest IS NOT NULL),seq);
        CREATE TABLE IF NOT EXISTS queue(job INTEGER PRIMARY KEY, due INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS rows_source ON rows(job,src);
        CREATE TABLE IF NOT EXISTS mappings(source TEXT, target TEXT, kind TEXT, src TEXT, dest TEXT NOT NULL, PRIMARY KEY(source,target,kind,src));
        CREATE TABLE IF NOT EXISTS remote(job INTEGER, seq INTEGER, dest TEXT, PRIMARY KEY(job,seq));
        CREATE INDEX IF NOT EXISTS remote_dest ON remote(job,dest);
        CREATE TABLE IF NOT EXISTS pages(job INTEGER, stage TEXT, cursor TEXT, PRIMARY KEY(job,stage,cursor));
        CREATE TABLE IF NOT EXISTS bookmark(id INTEGER PRIMARY KEY CHECK(id=1), value TEXT NOT NULL);
        UPDATE jobs SET stage='recheck',cursor=NULL WHERE stage IN ('apply','recheck');
        DELETE FROM remote WHERE job IN (SELECT id FROM jobs WHERE stage='recheck');
        DELETE FROM pages WHERE stage='recheck' AND job IN (SELECT id FROM jobs WHERE stage='recheck');")?;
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
pub fn start_apply(db: &mut Connection, id: i64) -> Result<()> {
    let (_, stage, _) = state(db, id)?;
    if !matches!(stage.as_str(), "review" | "conflict" | "uncertain") {
        return fail("Chưa thể kiểm tra đích.");
    }
    let missing: i64 = db.query_row(
        "SELECT count(*) FROM rows WHERE job=? AND dest IS NULL",
        [id],
        |r| r.get(0),
    )?;
    if missing > 0 {
        return fail("Còn mục cần ghép thủ công.");
    }
    let tx = db.transaction()?;
    reset_remote(&tx, id, "check")?;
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
    let mut stmt=db.prepare("SELECT seq,item,dest FROM rows WHERE job=? ORDER BY dest IS NOT NULL,seq LIMIT 30 OFFSET ?")?;
    let mut rows = Vec::new();
    for row in stmt.query_map(params![id, offset], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (seq, item, dest) = row?;
        rows.push(json!({"seq":seq,"item":serde_json::from_str::<Item>(&item)?,"dest":dest}));
    }
    Ok(
        json!({"id":id,"route":route,"stage":stage,"active":count(db,"SELECT count(*) FROM queue WHERE job=?",id)?!=0,"message":db.query_row("SELECT message FROM jobs WHERE id=?",[id],|r|r.get::<_,String>(0))?,"total":count(db,"SELECT count(*) FROM rows WHERE job=?",id)?,
        "missing":count(db,"SELECT count(*) FROM rows WHERE job=? AND dest IS NULL",id)?,
        "remote":count(db,"SELECT count(*) FROM remote WHERE job=?",id)?,"rows":rows}),
    )
}
fn pending(db: &Connection, id: i64, ordered: bool) -> Result<Option<(i64, String)>> {
    let sql = if ordered {
        "SELECT seq,dest FROM rows WHERE job=?1 AND seq>(SELECT coalesce(max(seq),0) FROM remote WHERE job=?1) ORDER BY seq LIMIT 1"
    } else {
        "SELECT seq,dest FROM rows WHERE job=?1 AND NOT EXISTS(SELECT 1 FROM remote WHERE job=?1 AND remote.dest=rows.dest) ORDER BY seq LIMIT 1"
    };
    Ok(db
        .query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}
pub fn prefix_ok(db: &Connection, id: i64) -> Result<bool> {
    Ok(count(db,"SELECT count(*) FROM remote d LEFT JOIN rows r ON r.job=d.job AND r.seq=d.seq WHERE d.job=? AND (r.dest IS NULL OR r.dest!=d.dest)",id)?==0)
}
pub async fn step(db: &mut Connection, api: &Api, id: i64) -> Result<()> {
    let (r, stage, cursor) = state(db, id)?;
    let ordered = r.kind == Kind::Playlist;
    match stage.as_str() {
        "read" | "check" | "verify" | "recheck" => {
            let source = stage == "read";
            let (service, collection) = if source {
                (r.source, &r.from_id)
            } else {
                (r.target, &r.to_id)
            };
            let page = api
                .page(service, r.kind, collection, cursor.as_deref())
                .await?;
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
            } else if source {
                "match"
            } else if ordered && !prefix_ok(&tx, id)? {
                "conflict"
            } else if pending(&tx, id, ordered)?.is_none() {
                "done"
            } else if stage == "verify" || stage == "recheck" {
                "uncertain"
            } else {
                "apply"
            };
            tx.execute(
                "UPDATE jobs SET stage=?,cursor=? WHERE id=?",
                params![next_stage, page.next, id],
            )?;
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
            for (seq, raw) in &batch {
                let item: Item = serde_json::from_str(raw)?;
                let known:Option<String>=db.query_row("SELECT dest FROM mappings WHERE source=? AND target=? AND kind=? AND src=?",
                    params![r.source.name(),r.target.name(),kind_key(&r),item.id],|r|r.get(0)).optional()?;
                let dest = if known.is_some() {
                    known
                } else if r.kind != Kind::Artists && !item.id.is_empty() {
                    api.resolve(r.target, &item).await?
                } else {
                    None
                };
                let tx = db.transaction()?;
                if let Some(d) = &dest {
                    tx.execute(
                        "INSERT OR IGNORE INTO mappings VALUES(?,?,?,?,?)",
                        params![r.source.name(), r.target.name(), kind_key(&r), item.id, d],
                    )?;
                }
                tx.execute(
                    "UPDATE rows SET dest=? WHERE job=? AND seq=?",
                    params![dest, id, seq],
                )?;
                tx.execute(
                    "UPDATE jobs SET cursor=? WHERE id=?",
                    params![seq.to_string(), id],
                )?;
                tx.commit()?;
            }
            if batch.len() < 16 {
                db.execute(
                    "UPDATE jobs SET stage='review',cursor=NULL WHERE id=?",
                    [id],
                )?;
            }
        }
        "apply" => {
            let limit = if r.target == Service::Youtube { 1 } else { 25 };
            // Read only the next bounded batch. A playlist keeps repeated occurrences.
            let lower = cursor.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
            let sql = if ordered {
                "SELECT seq,dest FROM rows WHERE job=?1 AND seq>(SELECT coalesce(max(seq),0) FROM remote WHERE job=?1) ORDER BY seq LIMIT ?2"
            } else {
                "SELECT seq,dest FROM rows WHERE job=?1 AND NOT EXISTS(SELECT 1 FROM remote WHERE job=?1 AND remote.dest=rows.dest) AND seq>?3 ORDER BY seq LIMIT ?2"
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
