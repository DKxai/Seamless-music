mod engine;
mod model;
mod provider;
use axum::{body::Body, extract::{DefaultBodyLimit, State, Request}, http::{header, StatusCode},
    middleware::{self,Next}, response::{Html,IntoResponse,Response}, routing::{get,post}, Json, Router};
use model::*;
use provider::Api;
use rusqlite::{Connection,OptionalExtension};
use serde_json::{json,Value};
use std::{env,path::PathBuf,sync::Arc};
use subtle::ConstantTimeEq;
use tokio::sync::{mpsc,oneshot};

type Message=(Command,oneshot::Sender<Result<Value>>);
#[derive(Clone)]
struct App { secret:Arc<String>, tx:mpsc::Sender<Message> }
#[derive(serde::Deserialize)]
#[serde(tag="op",rename_all="snake_case")]
enum Command {
    Status, Create{route:Route}, Job{id:i64,#[serde(default)]offset:i64}, Step{id:i64}, Apply{id:i64},
    Map{id:i64,seq:i64,dest:String}, Playing, Save{bookmark:Bookmark}, Load,
    Resolve{target:Service,item:Item}
}
#[derive(serde::Deserialize,serde::Serialize)]
struct Bookmark {title:String,artist:String,seconds:u32,#[serde(default)]isrc:String,
    #[serde(default)]links:std::collections::BTreeMap<String,String>}
async fn run(db:&mut Connection,api:&Api,c:Command)->Result<Value> {
    match c {
        Command::Status=>{
            let mut stmt=db.prepare("SELECT id,route,stage FROM jobs ORDER BY id DESC LIMIT 25")?;
            let mut jobs=Vec::new();
            for row in stmt.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))? {
                let (id,r,stage)=row?;jobs.push(json!({"id":id,"route":serde_json::from_str::<Route>(&r)?,"stage":stage}));
            }
            let services=[Service::Spotify,Service::Apple,Service::Tidal,Service::Youtube].map(|s| json!({"service":s,
                "configured":env::var(s.token_env()).is_ok_and(|x|!x.is_empty()) && (s!=Service::Apple || env::var("APPLE_USER_TOKEN").is_ok_and(|x|!x.is_empty()))}));
            Ok(json!({"jobs":jobs,"services":services}))
        },
        Command::Create{route}=>Ok(json!({"id":engine::create(db,&route)?})),
        Command::Job{id,offset}=>engine::summary(db,id,offset.max(0)),
        Command::Step{id}=>{engine::step(db,api,id).await?;Ok(json!({"stage":engine::state(db,id)?.1}))},
        Command::Apply{id}=>{
            let another:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE id<>? AND stage IN ('apply','check','recheck','verify'))",[id],|r|r.get(0))?;
            if another {return fail("Hãy hoàn tất lần ghi đang chạy trước.");}
            engine::start_apply(db,id)?; Ok(json!({}))
        },
        Command::Map{id,seq,dest}=>{engine::map(db,id,seq,&dest)?;Ok(json!({}))},
        Command::Playing=>api.playing().await,
        Command::Save{bookmark:b}=>{
            if b.title.trim().is_empty() || b.title.len()>600 || b.artist.len()>600 || b.isrc.len()>16 || b.links.len()>4
                || b.links.iter().any(|(s,id)|!["apple","spotify","tidal","youtube"].contains(&s.as_str()) || !valid_id(id)) {
                return fail("Tên bài, nghệ sĩ hoặc ID không hợp lệ.");
            }
            db.execute("INSERT OR REPLACE INTO bookmark VALUES(1,?)",[serde_json::to_string(&b)?])?;
            Ok(json!({}))
        },
        Command::Load=>{
            let v:Option<String>=db.query_row("SELECT value FROM bookmark WHERE id=1",[],|r|r.get(0)).optional()?;
            Ok(v.map(|s|serde_json::from_str(&s)).transpose()?.unwrap_or(Value::Null))
        },
        Command::Resolve{target,item}=>Ok(json!({"id":api.resolve(target,&item).await?}))
    }
}
async fn auth(State(app):State<App>,request:Request,next:Next)->Response {
    let value=request.headers().get(header::AUTHORIZATION).and_then(|h|h.to_str().ok()).and_then(|s|s.strip_prefix("Bearer ")).unwrap_or("");
    if !bool::from(value.as_bytes().ct_eq(app.secret.as_bytes())) {
        return (StatusCode::UNAUTHORIZED,Json(json!({"error":"Khóa truy cập không đúng."}))).into_response();
    }
    next.run(request).await
}
async fn action(State(app):State<App>,Json(c):Json<Command>)->Response {
    let (tx,rx)=oneshot::channel();
    if app.tx.try_send((c,tx)).is_err() {return (StatusCode::SERVICE_UNAVAILABLE,Json(json!({"error":"Server đang bận, thử lại sau."}))).into_response();}
    match rx.await {
        Ok(Ok(v))=>Json(v).into_response(),
        Ok(Err(e))=>(StatusCode::BAD_REQUEST,Json(json!({"error":e.0}))).into_response(),
        Err(_)=>StatusCode::INTERNAL_SERVER_ERROR.into_response()
    }
}
async fn headers(req:Request,next:Next)->Response<Body> {
    let mut r=next.run(req).await;
    for (key,value) in [("cache-control","no-store"),("x-content-type-options","nosniff"),("referrer-policy","no-referrer"),
        ("content-security-policy","default-src 'self'; style-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'")] {
        r.headers_mut().insert(axum::http::HeaderName::from_static(key),value.parse().unwrap());
    }
    r
}
#[tokio::main(flavor="current_thread")]
async fn main()->std::result::Result<(),Box<dyn std::error::Error>> {
    let secret=env::var("APP_KEY").map_err(|_|"Set APP_KEY to a random private access key of at least 24 characters")?;
    if secret.trim().len()<24 {return Err("APP_KEY must have at least 24 characters".into());}
    let dir=PathBuf::from(env::var("DATA_DIR").unwrap_or_else(|_|"data".into()));
    std::fs::create_dir_all(&dir)?;
    let mut db=Connection::open(dir.join("music.sqlite3"))?;
    engine::init(&db)?;
    let api=Api::new();
    let (tx,mut rx)=mpsc::channel::<Message>(8);
    let app=App{secret:Arc::new(secret),tx};
    let routes=Router::new().route("/api",post(action)).route_layer(middleware::from_fn_with_state(app.clone(),auth))
        .route("/",get(||async{Html(include_str!("../web/index.html"))}))
        .route("/app.js",get(||async{([(header::CONTENT_TYPE,"text/javascript; charset=utf-8")],include_str!("../web/app.js"))}))
        .route("/app.css",get(||async{([(header::CONTENT_TYPE,"text/css; charset=utf-8")],include_str!("../web/app.css"))}))
        .route("/healthz",get(||async{"ok"})).layer(DefaultBodyLimit::max(16384)).layer(middleware::from_fn(headers)).with_state(app);
    let host=env::var("HOST").unwrap_or_else(|_|"0.0.0.0".into());
    let port:u16=env::var("PORT").unwrap_or_else(|_|"8080".into()).parse()?;
    let listener=tokio::net::TcpListener::bind((host.as_str(),port)).await?;
    eprintln!("Seamless Music listening on {}",listener.local_addr()?);
    let actor=async move {while let Some((cmd,reply))=rx.recv().await {let _=reply.send(run(&mut db,&api,cmd).await);}};
    tokio::select! {result=axum::serve(listener,routes).into_future()=>result?, _=actor=>()}
    Ok(())
}
use std::future::IntoFuture;
