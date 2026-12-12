use crate::{engine, model::*};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS schedules(id INTEGER PRIMARY KEY, route TEXT NOT NULL, interval INTEGER NOT NULL,
            due INTEGER NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, anchor INTEGER NOT NULL, last_job INTEGER);
         CREATE UNIQUE INDEX IF NOT EXISTS schedules_route
         ON schedules(json_extract(route,'$.source'),json_extract(route,'$.target'),
            json_extract(route,'$.from_id'),json_extract(route,'$.to_id'));
         CREATE INDEX IF NOT EXISTS schedule_jobs ON schedules(last_job);
         CREATE TABLE IF NOT EXISTS scheduled_jobs(job INTEGER PRIMARY KEY);",
    )?;
    Ok(())
}

pub fn save(db: &Connection, anchor: i64, hours: i64) -> Result<Value> {
    let (route, stage, _) = engine::state(db, anchor)?;
    let allowed: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM rows WHERE job=?1)
        AND NOT EXISTS(SELECT 1 FROM rows WHERE job=?1 AND (dest IS NULL OR dest='' OR src=''))",
        [anchor],
        |r| r.get(0),
    )?;
    if crate::bulk::deferred(db, anchor)?
        || route.kind != Kind::Playlist
        || route.source == Service::File
        || route.target == Service::File
        || stage != "done"
        || !allowed
    {
        return fail("Hãy chuyển trọn vẹn một playlist giữa hai dịch vụ trước.");
    }
    if ![1, 6, 24, 168].contains(&hours) {
        return fail("Khoảng đồng bộ không hợp lệ.");
    }
    let existing: Option<i64> = db.query_row(
        "SELECT id FROM schedules WHERE json_extract(route,'$.source')=? AND json_extract(route,'$.target')=?
         AND json_extract(route,'$.from_id')=? AND json_extract(route,'$.to_id')=?",
        params![route.source.name(), route.target.name(), route.from_id, route.to_id], |r| r.get(0),
    ).optional()?;
    let interval = hours * 3600;
    if let Some(id) = existing {
        db.execute(
            "UPDATE schedules SET interval=?,due=unixepoch()+?,enabled=1 WHERE id=?",
            params![interval, interval, id],
        )?;
        return Ok(json!({"id":id}));
    }
    db.execute(
        "INSERT INTO schedules(route,interval,due,anchor) VALUES(?,?,unixepoch()+?,?)",
        params![serde_json::to_string(&route)?, interval, interval, anchor],
    )?;
    Ok(json!({"id":db.last_insert_rowid()}))
}

pub fn list(db: &Connection) -> Result<Value> {
    let mut stmt = db.prepare(
        "SELECT s.id,s.route,s.interval,s.due,s.enabled,s.last_job,j.stage,j.message,s.anchor,q.job IS NOT NULL FROM schedules s
         LEFT JOIN jobs j ON s.last_job=j.id LEFT JOIN queue q ON q.job=j.id ORDER BY s.enabled DESC,s.id DESC",
    )?;
    let mut list = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let raw: String = r.get(1)?;
        list.push(json!({"id":r.get::<_,i64>(0)?,"route":serde_json::from_str::<Route>(&raw)?,
            "hours":r.get::<_,i64>(2)?/3600,"due":r.get::<_,i64>(3)?,"enabled":r.get::<_,bool>(4)?,
            "job":r.get::<_,Option<i64>>(5)?,"stage":r.get::<_,Option<String>>(6)?,"message":r.get::<_,Option<String>>(7)?,
            "anchor":r.get::<_,i64>(8)?,"active":r.get::<_,bool>(9)?}));
    }
    Ok(json!(list))
}

pub fn set_enabled(db: &mut Connection, id: i64, enabled: bool) -> Result<()> {
    let tx = db.transaction()?;
    if tx.execute(
        "UPDATE schedules SET enabled=?,due=unixepoch()+interval WHERE id=?",
        params![enabled, id],
    )? == 0
    {
        return fail("Không tìm thấy lịch đồng bộ.");
    }
    if !enabled {
        // Do not let a suspended scheduled write continue in the background.
        tx.execute(
            "DELETE FROM queue WHERE job=(SELECT last_job FROM schedules WHERE id=?)",
            [id],
        )?;
        tx.execute(
            "UPDATE jobs SET stage='cancelled' WHERE id=(SELECT last_job FROM schedules WHERE id=?)
            AND stage NOT IN ('done','uncertain','conflict','recheck','verify')",
            [id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub fn enqueue(db: &mut Connection, requested: Option<i64>) -> Result<Option<i64>> {
    let tx = db.transaction()?;
    let row: Option<(i64, String)> = tx
        .query_row(
            "SELECT s.id,s.route FROM schedules s LEFT JOIN jobs j ON j.id=s.last_job
         WHERE s.enabled=1 AND (?1=s.id OR (?1 IS NULL AND s.due<=unixepoch()))
         AND (j.id IS NULL OR j.stage IN ('done','cancelled'))
         ORDER BY s.due,s.id LIMIT 1",
            [requested],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, raw)) = row else {
        return Ok(None);
    };
    let job = engine::create(&tx, &serde_json::from_str(&raw)?)?;
    tx.execute("INSERT INTO queue VALUES(?,0)", [job])?;
    tx.execute("INSERT INTO scheduled_jobs VALUES(?)", [job])?;
    tx.execute(
        "UPDATE schedules SET last_job=?,due=unixepoch()+interval WHERE id=?",
        params![job, id],
    )?;
    tx.commit()?;
    Ok(Some(job))
}

// Check both sides against the last verified run. A remote truncation is a user
// edit, even when the remaining tracks are still a prefix of today's playlist.
pub fn safe_prefix(db: &Connection, job: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT NOT EXISTS(
          SELECT 1 FROM schedules s JOIN rows old ON old.job=s.anchor
          LEFT JOIN rows current ON current.job=?1 AND current.seq=old.seq
          LEFT JOIN remote d ON d.job=?1 AND d.seq=old.seq
          WHERE s.last_job=?1 AND (old.src IS NOT current.src OR old.dest IS NOT current.dest OR old.dest IS NOT d.dest))",
        [job], |r|r.get(0))?)
}
pub fn approve(db: &mut Connection, job: i64) -> Result<()> {
    let (route, stage, _) = engine::state(db, job)?;
    if stage != "review" || engine::writer_busy(db, job, &route)? {
        return Ok(());
    }
    let eligible: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM schedules WHERE enabled=1 AND last_job=?1)
         AND EXISTS(SELECT 1 FROM rows WHERE job=?1)
         AND NOT EXISTS(SELECT 1 FROM rows WHERE job=?1 AND (dest IS NULL OR dest='' OR src=''))",
        [job],
        |r| r.get(0),
    )?;
    if eligible {
        engine::approve_batch(db, &[job])?;
    }
    Ok(())
}

// Retain manual transfers and the latest verified scheduled snapshot. Reclaim
// superseded automatic scans so an hourly sync cannot fill the disk with copies.
pub fn complete(db: &Connection, job: i64) -> Result<()> {
    let prior: Option<i64> = db
        .query_row(
            "SELECT anchor FROM schedules WHERE last_job=?",
            [job],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(prior) = prior {
        db.execute(
            "UPDATE schedules SET anchor=?,due=unixepoch()+interval WHERE last_job=?",
            params![job, job],
        )?;
        if db.execute("DELETE FROM scheduled_jobs WHERE job=?1 AND NOT EXISTS(SELECT 1 FROM schedules WHERE anchor=?1 OR last_job=?1)",[prior])?!=0 {
            for table in ["plan","remote","rows","pages","suggestions","queue"] {
                db.execute(&format!("DELETE FROM {table} WHERE job=?"),[prior])?;
            }
            db.execute("DELETE FROM jobs WHERE id=?",[prior])?;
        }
    }
    Ok(())
}
