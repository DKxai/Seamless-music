mod auth;
mod bulk;
mod engine;
mod library;
mod links;
mod model;
mod provider;
mod schedule;
#[cfg(test)]
mod transfer_tests;
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Query, Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use model::*;
use provider::Api;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{env, path::PathBuf, sync::Arc};
use subtle::ConstantTimeEq;
use tokio::sync::{mpsc, oneshot};

type Message = (Command, oneshot::Sender<Result<Value>>);
#[derive(Clone)]
struct App {
    secret: Arc<String>,
    tx: mpsc::Sender<Message>,
    ui: mpsc::Sender<Message>,
}
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Command {
    Connect {
        service: Service,
    },
    Finish {
        state: String,
        code: String,
    },
    Resume {
        id: i64,
    },
    Pause {
        id: i64,
    },
    Discover {
        link: String,
    },
    PlaySpotify {
        id: String,
        seconds: u32,
    },
    Status {
        before: Option<i64>,
    },
    Playlists {
        service: Service,
        cursor: Option<String>,
    },
    #[serde(skip)]
    Import {
        name: String,
        body: axum::body::Bytes,
    },
    Export {
        id: i64,
        #[serde(default)]
        after: i64,
    },
    ImportAll {
        source: Service,
        target: Service,
        likes: bool,
    },
    Inbox {
        #[serde(default)]
        offset: i64,
    },
    Preview {
        #[serde(default)]
        auto: bool,
        routes: Vec<Route>,
    },
    Approve {
        ids: Vec<i64>,
    },
    Skip {
        id: i64,
        seq: Option<i64>,
        #[serde(default)]
        undo: bool,
    },
    Attach {
        id: i64,
        to_id: String,
    },
    Cancel {
        id: i64,
    },
    Schedule {
        id: i64,
        hours: i64,
    },
    Schedules,
    Enable {
        id: i64,
        enabled: bool,
    },
    SyncNow {
        id: i64,
    },
    Create {
        route: Route,
    },
    Job {
        id: i64,
        #[serde(default)]
        offset: i64,
    },
    Step {
        id: i64,
    },
    Apply {
        id: i64,
    },
    Map {
        id: i64,
        seq: i64,
        dest: String,
    },
    Playing,
    Save {
        bookmark: Bookmark,
    },
    Load,
    Resolve {
        target: Service,
        item: Item,
    },
}
#[derive(serde::Deserialize, serde::Serialize)]
struct Bookmark {
    title: String,
    artist: String,
    seconds: u32,
    #[serde(default)]
    isrc: String,
    #[serde(default)]
    links: std::collections::BTreeMap<String, String>,
}
async fn run(db: &mut Connection, api: &Api, c: Command) -> Result<Value> {
    match c {
        Command::Discover { link } => links::discover(db, &api.client, &link, &api.market).await,
        Command::PlaySpotify { id, seconds } => {
            api.play_spotify(&id, seconds).await?;
            Ok(json!({}))
        }
        Command::Resume { id } => {
            let (_, s, _) = engine::state(db, id)?;
            if bulk::control(db, id, "resume")? {
                return Ok(json!({}));
            }
            if ![
                "read", "match", "create", "check", "apply", "verify", "recheck",
            ]
            .contains(&s.as_str())
            {
                return fail("Lần chuyển đang chờ duyệt.");
            }
            db.execute("DELETE FROM retries WHERE job=?", [id])?;
            db.execute("INSERT OR IGNORE INTO queue VALUES(?,0)", [id])?;
            Ok(json!({}))
        }
        Command::Pause { id } => {
            if !bulk::control(db, id, "pause")? {
                engine::pause(db, id)?;
            }
            Ok(json!({}))
        }
        Command::Connect { service } => Ok(json!({"url":api.auth.begin(service)?})),
        Command::Finish { state, code } => {
            api.auth.finish(&state, &code).await?;
            Ok(Value::Null)
        }
        Command::Playlists { service, cursor } => {
            if service == Service::File {
                library::playlists(db, cursor.as_deref())
            } else {
                api.playlists(service, cursor.as_deref()).await
            }
        }
        Command::Import { name, body } => library::import(db, &name, &body),
        Command::Export { id, after } => engine::export(db, id, after.max(0)),
        Command::Inbox { offset } => bulk::inbox(db, offset.max(0)),
        Command::ImportAll {
            source,
            target,
            likes,
        } => {
            if !api.auth.configured(source) || !api.auth.configured(target) {
                return fail("Kết nối nguồn và đích trước khi nhập toàn bộ.");
            }
            bulk::start(db, source, target, likes)
        }
        Command::Preview { routes, auto } => {
            if routes.is_empty() {
                return fail("Chọn ít nhất một playlist.");
            }
            let tx = db.transaction()?;
            let mut ids = Vec::new();
            for route in routes {
                let id = bulk::add(&tx, &route, auto)?;
                ids.push(id);
            }
            tx.commit()?;
            Ok(json!({"ids":ids}))
        }
        Command::Approve { ids } => {
            engine::approve_batch(db, &ids)?;
            Ok(json!({}))
        }
        Command::Skip { id, seq, undo } => {
            engine::skip(db, id, seq, undo)?;
            Ok(json!({}))
        }
        Command::Attach { id, to_id } => {
            engine::attach(db, id, &to_id)?;
            Ok(json!({}))
        }
        Command::Cancel { id } => {
            if !bulk::control(db, id, "cancel")? {
                engine::cancel(db, id)?;
            }
            Ok(json!({}))
        }
        Command::Schedule { id, hours } => schedule::save(db, id, hours),
        Command::Schedules => schedule::list(db),
        Command::Enable { id, enabled } => {
            schedule::set_enabled(db, id, enabled)?;
            Ok(json!({}))
        }
        Command::SyncNow { id } => {
            let job = schedule::enqueue(db, Some(id))?
                .ok_or_else(|| Error("Bật lịch và hoàn tất lần đồng bộ trước.".into()))?;
            Ok(json!({"id":job}))
        }
        Command::Status { before } => {
            let mut stmt=db.prepare("SELECT j.id,j.route,j.stage,j.message, q.job IS NOT NULL,
                (SELECT count(*) FROM rows WHERE job=j.id),
                (SELECT count(*) FROM rows WHERE job=j.id AND dest IS NULL),
                (SELECT count(*) FROM rows WHERE job=j.id AND dest=''),q.due
                FROM jobs j LEFT JOIN queue q ON q.job=j.id WHERE j.id<? AND NOT EXISTS(SELECT 1 FROM members WHERE job=j.id) ORDER BY j.id DESC LIMIT 31")?;
            let mut jobs = Vec::new();
            let mut cursor = stmt.query([before.unwrap_or(i64::MAX)])?;
            while let Some(r) = cursor.next()? {
                let route: Route = serde_json::from_str(&r.get::<_, String>(1)?)?;
                let id: i64 = r.get(0)?;
                let batch = if bulk::is_batch(db, id)? {
                    Some(bulk::stats(db, id)?)
                } else {
                    None
                };
                jobs.push(json!({"id":id,"route":route,"batch":batch,"stage":r.get::<_,String>(2)?,
                    "message":r.get::<_,String>(3)?,"active":r.get::<_,bool>(4)?,"total":r.get::<_,i64>(5)?,
                    "missing":r.get::<_,i64>(6)?,"skipped":r.get::<_,i64>(7)?,"due":r.get::<_,Option<i64>>(8)?}));
            }
            let next = if jobs.len() > 30 {
                jobs.truncate(30);
                jobs.last().and_then(|v| v["id"].as_i64())
            } else {
                None
            };
            let active: i64 = db.query_row("SELECT count(*) FROM queue", [], |r| r.get(0))?;
            let review:i64=db.query_row("SELECT count(*) FROM jobs WHERE stage IN ('review','conflict','new_unknown','uncertain')",[],|r|r.get(0))?;
            let services = [
                Service::Spotify,
                Service::Apple,
                Service::Tidal,
                Service::Youtube,
            ]
            .map(|s| {
                json!({"service":s,
                "configured":api.auth.configured(s),"connectable":api.auth.connectable(s)})
            });
            Ok(json!({"jobs":jobs,"services":services,"next":next,"active":active,"review":review}))
        }
        Command::Create { route } => Ok(json!({"id":engine::create(db,&route)?})),
        Command::Job { id, offset } => {
            if bulk::is_batch(db, id)? {
                bulk::detail(db, id, offset.max(0))
            } else {
                engine::summary(db, id, offset.max(0))
            }
        }
        Command::Step { id } => {
            engine::step(db, api, id).await?;
            Ok(json!({"stage":engine::state(db,id)?.1}))
        }
        Command::Apply { id } => {
            engine::approve_batch(db, &[id])?;
            Ok(json!({}))
        }
        Command::Map { id, seq, dest } => {
            engine::map(db, id, seq, &dest)?;
            if bulk::automatic(db, id)? {
                bulk::advance(db, id)?;
            }
            Ok(json!({}))
        }
        Command::Playing => api.playing().await,
        Command::Save { bookmark: b } => {
            if b.title.trim().is_empty()
                || b.title.len() > 600
                || b.artist.len() > 600
                || b.isrc.len() > 16
                || b.links.len() > 4
                || b.links.iter().any(|(s, id)| {
                    !["apple", "spotify", "tidal", "youtube"].contains(&s.as_str()) || !valid_id(id)
                })
            {
                return fail("Tên bài, nghệ sĩ hoặc ID không hợp lệ.");
            }
            db.execute(
                "INSERT OR REPLACE INTO bookmark VALUES(1,?)",
                [serde_json::to_string(&b)?],
            )?;
            Ok(json!({}))
        }
        Command::Load => {
            let v: Option<String> = db
                .query_row("SELECT value FROM bookmark WHERE id=1", [], |r| r.get(0))
                .optional()?;
            Ok(v.map(|s| serde_json::from_str(&s))
                .transpose()?
                .unwrap_or(Value::Null))
        }
        Command::Resolve { target, item } => Ok(json!({"id":api.resolve(target,&item).await?})),
    }
}
async fn auth(State(app): State<App>, request: Request, next: Next) -> Response {
    let value = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .unwrap_or("");
    if !bool::from(value.as_bytes().ct_eq(app.secret.as_bytes())) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error":"Khóa truy cập không đúng."})),
        )
            .into_response();
    }
    next.run(request).await
}
#[derive(serde::Deserialize)]
struct ImportName {
    name: String,
}
async fn upload(
    State(app): State<App>,
    Query(q): Query<ImportName>,
    body: axum::body::Bytes,
) -> Response {
    action(State(app), Json(Command::Import { name: q.name, body })).await
}
async fn action(State(app): State<App>, Json(c): Json<Command>) -> Response {
    let (tx, rx) = oneshot::channel();
    let sender = match c {
        Command::Status { .. }
        | Command::ImportAll { .. }
        | Command::Preview { .. }
        | Command::Inbox { .. }
        | Command::Job { .. }
        | Command::Load
        | Command::Schedules
        | Command::Export { .. } => &app.ui,
        _ => &app.tx,
    };
    if sender.try_send((c, tx)).is_err() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error":"Server đang bận, thử lại sau."})),
        )
            .into_response();
    }
    match rx.await {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, Json(json!({"error":e.0}))).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
#[derive(serde::Deserialize)]
struct Callback {
    state: String,
    code: Option<String>,
}
async fn callback(State(app): State<App>, Query(q): Query<Callback>) -> Response {
    let Some(code) = q.code else {
        return "Đăng nhập đã hủy. Bạn có thể đóng trang này.".into_response();
    };
    let (tx, rx) = oneshot::channel();
    if app
        .tx
        .try_send((
            Command::Finish {
                state: q.state,
                code,
            },
            tx,
        ))
        .is_err()
    {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    match rx.await {
        Ok(Ok(_)) => {
            "Đã kết nối. Đóng trang này và làm mới trạng thái trong Seamless Music.".into_response()
        }
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, e.0).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
async fn background(db: &mut Connection, api: &Api) -> Result<bool> {
    schedule::enqueue(db, None)?;
    let id: Option<i64> = db
        .query_row(
            "SELECT job FROM queue WHERE due<=unixepoch() ORDER BY due,job LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let Some(id) = id else {
        return Ok(false);
    };
    let result = engine::step(db, api, id)
        .await
        .and_then(|_| bulk::advance(db, id));
    let (route, stage, _) = engine::state(db, id)?;
    let tx = db.transaction()?;
    if let Err(e) = result {
        tx.execute(
            "UPDATE jobs SET message=? WHERE id=?",
            rusqlite::params![e.0, id],
        )?;
        let service = if matches!(stage.as_str(), "read" | "scan") {
            route.source
        } else {
            route.target
        };
        let wait = api.auth.remaining(service)?;
        let tries:i64=tx.query_row("INSERT INTO retries VALUES(?,1) ON CONFLICT(job) DO UPDATE SET attempts=attempts+1 RETURNING attempts",[id],|r|r.get(0))?;
        if wait > 0 && tries <= 4 && stage != "new_unknown" {
            tx.execute(
                "UPDATE queue SET due=unixepoch()+? WHERE job=?",
                rusqlite::params![wait, id],
            )?;
        } else {
            tx.execute("DELETE FROM queue WHERE job=?", [id])?;
        }
    } else {
        tx.execute("DELETE FROM retries WHERE job=?", [id])?;
        tx.execute("UPDATE jobs SET message='' WHERE id=?", [id])?;
        if [
            "listed",
            "empty",
            "review",
            "conflict",
            "uncertain",
            "new_unknown",
            "cancelled",
            "done",
        ]
        .contains(&stage.as_str())
        {
            tx.execute("DELETE FROM queue WHERE job=?", [id])?;
        } else {
            tx.execute("UPDATE queue SET due=unixepoch() WHERE job=?", [id])?;
        }
    }
    tx.commit()?;
    Ok(true)
}
async fn headers(req: Request, next: Next) -> Response<Body> {
    let mut r = next.run(req).await;
    for (key,value) in [("cache-control","no-store"),("x-content-type-options","nosniff"),("referrer-policy","no-referrer"),
        ("content-security-policy","default-src 'self'; style-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'")] {
        r.headers_mut().insert(axum::http::HeaderName::from_static(key),value.parse().unwrap());
    }
    r
}
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let secret = env::var("APP_KEY")
        .map_err(|_| "Set APP_KEY to a random private access key of at least 24 characters")?;
    if secret.trim().len() < 24 {
        return Err("APP_KEY must have at least 24 characters".into());
    }
    let dir = PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_| "data".into()));
    std::fs::create_dir_all(&dir)?;
    let mut db = Connection::open(dir.join("music.sqlite3"))?;
    engine::init(&db)?;
    let api = Api::new(&dir)?;
    let (tx, mut rx) = mpsc::channel::<Message>(8);
    let (ui, mut ui_rx) = mpsc::channel::<Message>(16);
    let mut ui_db = Connection::open(dir.join("music.sqlite3"))?;
    ui_db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA cache_size=-2048;")?;
    let app = App {
        ui,
        secret: Arc::new(secret),
        tx,
    };
    let routes = Router::new()
        .route(
            "/api",
            post(action).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/import",
            post(upload).layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route_layer(middleware::from_fn_with_state(app.clone(), auth))
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/app.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../web/app.css"),
                )
            }),
        )
        .route(
            "/cover.svg",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/svg+xml")],
                    include_str!("../web/cover.svg"),
                )
            }),
        )
        .route("/oauth/callback", get(callback))
        .route("/healthz", get(|| async { "ok" }))
        .layer(middleware::from_fn(headers))
        .with_state(app);
    let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = env::var("PORT").unwrap_or_else(|_| "8080".into()).parse()?;
    let listener = tokio::net::TcpListener::bind((host.as_str(), port)).await?;
    eprintln!("Seamless Music listening on {}", listener.local_addr()?);
    // Reads and new queue submissions stay responsive during provider I/O.
    // Mutations of existing jobs stay serialized with the network worker.
    let foreground = async {
        while let Some((cmd, reply)) = ui_rx.recv().await {
            let _ = reply.send(run(&mut ui_db, &api, cmd).await);
        }
    };
    let actor = async {
        // Drain ready work immediately. Only idle workers sleep.
        let mut busy = false;
        loop {
            tokio::select! {
                cmd=rx.recv()=>{let Some((cmd,reply))=cmd else {break;};
                    let _=reply.send(run(&mut db,&api,cmd).await);busy=true;
                }
                _=async {if busy {tokio::task::yield_now().await} else {tokio::time::sleep(std::time::Duration::from_millis(350)).await}}=>{
                    busy=background(&mut db,&api).await.unwrap_or_else(|e| {eprintln!("Worker: {e}");false});
                }
            }
        }
    };
    tokio::select! {result=axum::serve(listener,routes).into_future()=>result?, _=actor=>(),_=foreground=>()}
    Ok(())
}
use std::future::IntoFuture;
