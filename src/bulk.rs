// One consent starts a durable, paginated scan. Discovering a page, queuing
// its children and advancing its cursor are one SQLite transaction.
use crate::{engine, library, model::*, provider::Api};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub fn init(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS batches(id INTEGER PRIMARY KEY,likes INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS members(batch INTEGER NOT NULL,source TEXT NOT NULL,job INTEGER UNIQUE NOT NULL,
            PRIMARY KEY(batch,source));
        CREATE TABLE IF NOT EXISTS deferred(job INTEGER NOT NULL,seq INTEGER NOT NULL,PRIMARY KEY(job,seq));
        CREATE TABLE IF NOT EXISTS misses(batch INTEGER NOT NULL,src TEXT NOT NULL,job INTEGER NOT NULL,seq INTEGER NOT NULL,PRIMARY KEY(batch,src));
        CREATE TABLE IF NOT EXISTS automatic(job INTEGER PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS retries(job INTEGER PRIMARY KEY,attempts INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS jobs_stage ON jobs(stage);")?;
    Ok(())
}
pub fn start(db: &mut Connection, source: Service, target: Service, likes: bool) -> Result<Value> {
    if source == target && target != Service::File {
        return fail("Hãy chọn hai dịch vụ khác nhau.");
    }
    let route = Route {
        source,
        target,
        kind: Kind::Playlist,
        from_id: String::new(),
        to_id: String::new(),
        name: "Toàn bộ thư viện".into(),
    };
    let raw = serde_json::to_string(&route)?;
    // Double submissions and lost HTTP responses must not create a second live copy.
    let existing: Option<i64>=db.query_row("SELECT b.id FROM batches b JOIN jobs j ON b.id=j.id
        WHERE j.route=? AND j.stage<>'cancelled' AND (j.stage='scan' OR EXISTS(
          SELECT 1 FROM members m JOIN jobs c ON c.id=m.job WHERE m.batch=b.id AND c.stage NOT IN ('done','cancelled','empty')))
          ORDER BY b.id DESC LIMIT 1", [&raw], |r|r.get(0)).optional()?;
    if let Some(id) = existing {
        if likes && source != Service::File {
            let tx = db.transaction()?;
            if tx.execute("UPDATE batches SET likes=1 WHERE id=? AND likes=0", [id])? != 0 {
                child(
                    &tx,
                    id,
                    &Route {
                        kind: Kind::Likes,
                        name: "Bài yêu thích".into(),
                        ..route
                    },
                )?;
            }
            tx.commit()?;
        }
        return Ok(json!({"id":id,"existing":true}));
    }
    let tx = db.transaction()?;
    tx.execute("INSERT INTO jobs(route,stage) VALUES(?,'scan')", [raw])?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO batches VALUES(?,?)",
        params![id, likes && source != Service::File],
    )?;
    tx.execute("INSERT INTO queue VALUES(?,0)", [id])?;
    // Liked songs are a separate feed and can progress even if the provider
    // blocks playlist discovery or a later page of the library.
    if likes && source != Service::File {
        child(
            &tx,
            id,
            &Route {
                kind: Kind::Likes,
                name: "Bài yêu thích".into(),
                ..route
            },
        )?;
    }
    tx.commit()?;
    Ok(json!({"id":id}))
}
pub fn add(db: &Connection, route: &Route, auto: bool) -> Result<i64> {
    let id = engine::create(db, route)?;
    db.execute("INSERT INTO queue VALUES(?,0)", [id])?;
    if auto && route.target != Service::File {
        db.execute("INSERT INTO automatic VALUES(?)", [id])?;
    }
    Ok(id)
}
fn child(db: &Connection, batch: i64, route: &Route) -> Result<()> {
    let key = if route.kind == Kind::Likes {
        ":likes"
    } else {
        &route.from_id
    };
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM members WHERE batch=? AND source=?)",
        params![batch, key],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    let job = add(db, route, true)?;
    db.execute(
        "INSERT INTO members VALUES(?,?,?)",
        params![batch, key, job],
    )?;
    Ok(())
}
pub async fn scan(
    db: &mut Connection,
    api: &Api,
    id: i64,
    route: Route,
    cursor: Option<String>,
) -> Result<()> {
    let page = if route.source == Service::File {
        library::playlists(db, cursor.as_deref())?
    } else {
        api.playlists(route.source, cursor.as_deref()).await?
    };
    record_page(db, id, route, page)
}
fn record_page(db: &mut Connection, id: i64, route: Route, page: Value) -> Result<()> {
    let tx = db.transaction()?;
    let next = page["next"].as_str();
    if let Some(next) = next {
        if tx.execute(
            "INSERT OR IGNORE INTO pages VALUES(?,'scan',?)",
            params![id, next],
        )? == 0
        {
            return fail("Dịch vụ trả vòng lặp phân trang playlist.");
        }
    }
    for playlist in page["items"]
        .as_array()
        .ok_or_else(|| Error("Không đọc được thư viện.".into()))?
    {
        let from_id = playlist["id"].as_str().unwrap_or_default();
        if !valid_id(from_id) {
            return fail("Playlist thiếu ID.");
        }
        let name = playlist["name"].as_str().unwrap_or_default().trim();
        let name = if name.is_empty() { from_id } else { name };
        child(
            &tx,
            id,
            &Route {
                from_id: from_id.into(),
                name: name.chars().take(100).collect(),
                ..route.clone()
            },
        )?;
    }
    tx.execute(
        "UPDATE jobs SET stage=?,cursor=? WHERE id=?",
        params![if next.is_some() { "scan" } else { "listed" }, next, id],
    )?;
    tx.commit()?;
    Ok(())
}
pub fn automatic(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM automatic WHERE job=?)",
        [id],
        |r| r.get(0),
    )?)
}
pub fn deferred(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM deferred WHERE job=?)",
        [id],
        |r| r.get(0),
    )?)
}
fn is_member(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM members WHERE job=?)",
        [id],
        |r| r.get(0),
    )?)
}
// A single choice also resolves the same recording in every waiting collection
// in this specific import. Never edit a finished job, skipped item or other batch.
pub fn share_choice(db: &Connection, job: i64, src: &str, dest: &str) -> Result<()> {
    let mut stmt = db.prepare(
        "SELECT DISTINCT m.job FROM members m JOIN jobs j ON j.id=m.job
        JOIN rows r ON r.job=m.job WHERE m.batch=(SELECT batch FROM members WHERE job=?1)
        AND m.job<>?1 AND j.stage='review' AND r.src=?2 AND r.dest IS NULL",
    )?;
    let ids = stmt
        .query_map(params![job, src], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        db.execute(
            "UPDATE rows SET dest=? WHERE job=? AND src=? AND dest IS NULL",
            params![dest, id, src],
        )?;
        db.execute("INSERT OR IGNORE INTO queue SELECT ?1,0 WHERE NOT EXISTS(SELECT 1 FROM rows WHERE job=?1 AND dest IS NULL)",[id])?;
    }
    Ok(())
}
pub fn advance(db: &mut Connection, id: i64) -> Result<()> {
    let (route, stage, _) = engine::state(db, id)?;
    if stage != "review" {
        return Ok(());
    }
    if !automatic(db, id)? {
        return crate::schedule::approve(db, id);
    }
    if engine::writer_busy(db, id, &route)? {
        return Ok(());
    }
    // Another playlist may have supplied a manual match while this one was writing.
    if is_member(db, id)? {
        db.execute(
            "UPDATE rows SET dest=m.dest FROM mappings m WHERE rows.job=?1 AND rows.dest IS NULL
            AND m.source=?2 AND m.target=?3 AND m.kind='track' AND m.src=rows.src",
            params![id, route.source.name(), route.target.name()],
        )?;
    }
    let (total,ready,missing):(i64,i64,i64)=db.query_row(
        "SELECT count(*),count(*) FILTER(WHERE dest<>''),count(*) FILTER(WHERE dest IS NULL) FROM rows WHERE job=?",
        [id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    // Import all can transfer confident recordings immediately. The user can
    // later append reviewed matches without rewriting an existing playlist.
    if missing > 0 && (ready == 0 || deferred(db, id)? || !is_member(db, id)?) {
        return Ok(());
    }
    if ready == 0 && (total > 0 || route.kind != Kind::Playlist || !route.to_id.is_empty()) {
        db.execute("UPDATE jobs SET stage='empty' WHERE id=?", [id])?;
        return Ok(());
    }
    let tx = db.transaction()?;
    if missing > 0 {
        tx.execute(
            "INSERT INTO deferred SELECT job,seq FROM rows WHERE job=? AND dest IS NULL",
            [id],
        )?;
    }
    engine::start_apply(&tx, id)?;
    tx.commit()?;
    Ok(())
}
pub fn stats(db: &Connection, id: i64) -> Result<Value> {
    Ok(db.query_row(
        "SELECT count(*),count(*) FILTER(WHERE j.stage IN ('done','empty')),
        count(q.job),count(*) FILTER(WHERE q.job IS NULL AND j.stage NOT IN ('done','empty','cancelled')),
        count(*) FILTER(WHERE j.stage='cancelled')
        FROM members m JOIN jobs j ON m.job=j.id LEFT JOIN queue q ON q.job=m.job WHERE m.batch=?",
        [id],|r|Ok(json!({"total":r.get::<_,i64>(0)?,"done":r.get::<_,i64>(1)?,"active":r.get::<_,i64>(2)?,
        "pending":r.get::<_,i64>(3)?,"cancelled":r.get::<_,i64>(4)?})))?)
}
pub fn detail(db: &Connection, id: i64, offset: i64) -> Result<Value> {
    let (route, stage, _) = engine::state(db, id)?;
    let mut stmt=db.prepare("SELECT j.id,j.route,j.stage,j.message,q.job IS NOT NULL,
        (SELECT count(*) FROM rows WHERE job=j.id),(SELECT count(*) FROM rows WHERE job=j.id AND dest IS NULL)
        FROM members m JOIN jobs j ON m.job=j.id LEFT JOIN queue q ON q.job=m.job WHERE m.batch=?
        ORDER BY j.id LIMIT 30 OFFSET ?")?;
    let mut rows = stmt.query(params![id, offset])?;
    let mut jobs = Vec::new();
    while let Some(row) = rows.next()? {
        jobs.push(json!({"id":row.get::<_,i64>(0)?,"route":serde_json::from_str::<Route>(&row.get::<_,String>(1)?)?,
            "stage":row.get::<_,String>(2)?,"message":row.get::<_,String>(3)?,"active":row.get::<_,bool>(4)?,
            "total":row.get::<_,i64>(5)?,"missing":row.get::<_,i64>(6)?}));
    }
    let (message, active): (String, bool) = db.query_row(
        "SELECT message,EXISTS(SELECT 1 FROM queue WHERE job=?1) FROM jobs WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(
        json!({"id":id,"route":route,"stage":stage,"message":message,"active":active,"batch":stats(db,id)?,"jobs":jobs}),
    )
}
pub fn inbox(db: &Connection, offset: i64) -> Result<Value> {
    let mut stmt = db.prepare(
        "SELECT r.job,j.route,r.seq,r.item,s.value FROM jobs j JOIN rows r ON j.id=r.job
        LEFT JOIN suggestions s ON s.job=r.job AND s.seq=r.seq
        WHERE j.stage='review' AND r.dest IS NULL ORDER BY j.id DESC,r.seq LIMIT 31 OFFSET ?",
    )?;
    let mut rows = stmt.query([offset])?;
    let mut list = Vec::new();
    while let Some(r) = rows.next()? {
        let suggestions = r
            .get::<_, Option<String>>(4)?
            .map(|s| serde_json::from_str::<Vec<Item>>(&s))
            .transpose()?
            .unwrap_or_default();
        list.push(json!({"id":r.get::<_,i64>(0)?,"route":serde_json::from_str::<Route>(&r.get::<_,String>(1)?)?,
            "seq":r.get::<_,i64>(2)?,"item":serde_json::from_str::<Item>(&r.get::<_,String>(3)?)?,"suggestions":suggestions,"automatic":automatic(db,r.get(0)?)?}));
    }
    let more = list.len() > 30;
    list.truncate(30);
    Ok(json!({"items":list,"more":more}))
}

pub fn is_batch(db: &Connection, id: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM batches WHERE id=?)",
        [id],
        |r| r.get(0),
    )?)
}
pub fn control(db: &mut Connection, id: i64, action: &str) -> Result<bool> {
    if !is_batch(db, id)? {
        return Ok(false);
    }
    let tx = db.transaction()?;
    // Pausing a write invalidates any partial view of its destination.
    let group = "SELECT ?1 UNION SELECT job FROM members WHERE batch=?1";
    if action == "resume" {
        tx.execute(&format!("DELETE FROM retries WHERE job IN ({group})"), [id])?;
        tx.execute(&format!("INSERT OR IGNORE INTO queue SELECT id,0 FROM jobs WHERE id IN ({group}) AND stage IN
            ('scan','read','match','check','apply','create','verify','recheck')"),[id])?;
    } else {
        tx.execute(&format!("DELETE FROM queue WHERE job IN ({group})"), [id])?;
        if action == "cancel" {
            tx.execute(&format!("UPDATE jobs SET stage='cancelled',message='' WHERE id IN ({group}) AND stage NOT IN ('done','empty')"),[id])?;
        } else {
            let checks="SELECT id FROM jobs WHERE id IN (SELECT job FROM members WHERE batch=?1) AND stage IN ('check','apply')";
            tx.execute(&format!("DELETE FROM remote WHERE job IN ({checks})"), [id])?;
            tx.execute(
                &format!("DELETE FROM pages WHERE stage='check' AND job IN ({checks})"),
                [id],
            )?;
            tx.execute(
                &format!("UPDATE jobs SET stage='check',cursor=NULL WHERE id IN ({checks})"),
                [id],
            )?;
        }
    }
    tx.commit()?;
    Ok(true)
}
