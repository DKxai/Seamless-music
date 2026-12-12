use crate::model::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::HashMap,
    env,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;

struct Config {
    authorize: &'static str,
    token: &'static str,
    scope: &'static str,
    id: &'static str,
    secret: &'static str,
}
fn config(s: Service) -> Result<Config> {
    Ok(match s {
        Service::Spotify=>Config{authorize:"https://accounts.spotify.com/authorize",token:"https://accounts.spotify.com/api/token",
            scope:"user-read-currently-playing user-library-read user-library-modify user-follow-read user-follow-modify playlist-read-private playlist-read-collaborative playlist-modify-private playlist-modify-public user-modify-playback-state",
            id:"SPOTIFY_CLIENT_ID",secret:"SPOTIFY_CLIENT_SECRET"},
        Service::Youtube=>Config{authorize:"https://accounts.google.com/o/oauth2/v2/auth",token:"https://oauth2.googleapis.com/token",
            scope:"https://www.googleapis.com/auth/youtube.force-ssl",id:"GOOGLE_CLIENT_ID",secret:"GOOGLE_CLIENT_SECRET"},
        Service::Tidal=>Config{authorize:"https://login.tidal.com/authorize",token:"https://auth.tidal.com/v1/oauth2/token",
            scope:"user.read collection.read collection.write playlists.read playlists.write",id:"TIDAL_CLIENT_ID",secret:"TIDAL_CLIENT_SECRET"},
        Service::File | Service::Apple=>return fail("Cấu hình hai token MusicKit của Apple trên server.")
    })
}
pub fn var(name: &str) -> Result<String> {
    env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| Error(format!("Cần cấu hình {name}.")))
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn nonce() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Error("Thiếu nguồn ngẫu nhiên hệ thống.".into()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn redirect() -> Result<String> {
    let mut u =
        Url::parse(&var("PUBLIC_URL")?).map_err(|_| Error("PUBLIC_URL không hợp lệ.".into()))?;
    if !(u.scheme() == "https" || (u.scheme() == "http" && u.host_str() == Some("127.0.0.1"))) {
        return fail("Dùng URL HTTPS công khai hoặc HTTP 127.0.0.1.");
    }
    u.set_path("/oauth/callback");
    u.set_query(None);
    u.set_fragment(None);
    Ok(u.to_string())
}
struct Attempt {
    service: Service,
    verifier: String,
    created: Instant,
}
#[derive(Deserialize)]
struct Token {
    access_token: String,
    expires_in: Option<i64>,
    refresh_token: Option<String>,
}
pub struct Auth {
    db: Connection,
    pending: RefCell<HashMap<String, Attempt>>,
    client: reqwest::Client,
    refresh_lock: tokio::sync::Mutex<()>,
}
impl Auth {
    pub fn new(dir: &Path, client: reqwest::Client) -> Result<Self> {
        Self::with_db(Connection::open(dir.join("accounts.sqlite3"))?, client)
    }
    pub(crate) fn with_db(db: Connection, client: reqwest::Client) -> Result<Self> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS tokens(service TEXT PRIMARY KEY, access TEXT, refresh TEXT, expires INTEGER);
            CREATE TABLE IF NOT EXISTS cooldown(service TEXT PRIMARY KEY, until INTEGER NOT NULL);")?;
        Ok(Self {
            db,
            pending: RefCell::new(HashMap::new()),
            client,
            refresh_lock: tokio::sync::Mutex::new(()),
        })
    }
    pub fn configured(&self, s: Service) -> bool {
        if s == Service::File {
            return true;
        }
        if s == Service::Apple {
            return var(s.token_env()).is_ok() && var("APPLE_USER_TOKEN").is_ok();
        }
        var(s.token_env()).is_ok()
            || self
                .db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM tokens WHERE service=?)",
                    [s.name()],
                    |r| r.get(0),
                )
                .unwrap_or(false)
    }
    pub fn connectable(&self, s: Service) -> bool {
        config(s).is_ok_and(|c| var(c.id).is_ok()) && redirect().is_ok()
    }
    pub fn begin(&self, s: Service) -> Result<String> {
        let c = config(s)?;
        let id = var(c.id)?;
        let callback = redirect()?;
        let state = nonce()?;
        let verifier = nonce()?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut u = Url::parse(c.authorize).unwrap();
        u.query_pairs_mut().extend_pairs([
            ("client_id", id.as_str()),
            ("response_type", "code"),
            ("redirect_uri", &callback),
            ("scope", c.scope),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        if s == Service::Youtube {
            u.query_pairs_mut()
                .extend_pairs([("access_type", "offline"), ("prompt", "consent")]);
        }
        let mut pending = self.pending.borrow_mut();
        pending.retain(|_, a| a.created.elapsed() < Duration::from_secs(600) && a.service != s);
        pending.insert(
            state,
            Attempt {
                service: s,
                verifier,
                created: Instant::now(),
            },
        );
        Ok(u.into())
    }
    pub async fn finish(&self, state: &str, code: &str) -> Result<()> {
        let a = self
            .pending
            .borrow_mut()
            .remove(state)
            .filter(|a| a.created.elapsed() < Duration::from_secs(600))
            .ok_or_else(|| Error("Phiên đăng nhập hết hạn. Hãy kết nối lại.".into()))?;
        let callback = redirect()?;
        self.exchange(
            a.service,
            &[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &callback),
                ("code_verifier", &a.verifier),
            ],
            None,
        )
        .await?;
        Ok(())
    }
    async fn exchange(
        &self,
        s: Service,
        fields: &[(&str, &str)],
        old: Option<&str>,
    ) -> Result<String> {
        let c = config(s)?;
        let id = var(c.id)?;
        let secret = env::var(c.secret).ok().filter(|x| !x.is_empty());
        let mut form = fields.to_vec();
        form.push(("client_id", &id));
        let mut req = self.client.post(c.token);
        if let Some(ref secret) = secret {
            if s == Service::Spotify {
                req = req.basic_auth(&id, Some(secret));
            } else {
                form.push(("client_secret", secret));
            }
        }
        let res = req
            .form(&form)
            .send()
            .await
            .map_err(|_| Error("Máy chủ đăng nhập chưa phản hồi.".into()))?;
        if !res.status().is_success() {
            return Err(Error(format!(
                "{}: đăng nhập trả HTTP {}. Kiểm tra cấu hình hoặc kết nối lại.",
                s.name(),
                res.status().as_u16()
            )));
        }
        let t: Token = res
            .json()
            .await
            .map_err(|_| Error("Không đọc được token.".into()))?;
        self.db.execute(
            "INSERT OR REPLACE INTO tokens VALUES(?,?,?,?)",
            params![
                s.name(),
                t.access_token,
                t.refresh_token.as_deref().or(old),
                now() + t.expires_in.unwrap_or(3600)
            ],
        )?;
        Ok(t.access_token)
    }
    pub async fn token(&self, s: Service) -> Result<String> {
        let _guard = self.refresh_lock.lock().await;
        let row: Option<(String, Option<String>, i64)> = self
            .db
            .query_row(
                "SELECT access,refresh,expires FROM tokens WHERE service=?",
                [s.name()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((access, refresh, expires)) = row {
            if expires > now() + 30 {
                return Ok(access);
            }
            let refresh = refresh
                .ok_or_else(|| Error("Phiên đã hết hạn. Hãy kết nối lại dịch vụ.".into()))?;
            return self
                .exchange(
                    s,
                    &[("grant_type", "refresh_token"), ("refresh_token", &refresh)],
                    Some(&refresh),
                )
                .await;
        }
        var(s.token_env())
    }
    pub fn remaining(&self, s: Service) -> Result<i64> {
        self.remaining_key(s.name())
    }
    pub fn remaining_key(&self, key: &str) -> Result<i64> {
        let until: i64 = self
            .db
            .query_row("SELECT until FROM cooldown WHERE service=?", [key], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or(0);
        Ok((until - now()).max(0))
    }
    pub fn wait(&self, s: Service) -> Result<()> {
        let until = now() + self.remaining(s)?;
        if until > now() {
            return Err(Error(format!(
                "{} yêu cầu chờ {} giây. Tiến độ đã lưu.",
                s.name(),
                until - now()
            )));
        }
        Ok(())
    }
    pub fn defer(&self, s: Service, seconds: i64) -> Result<()> {
        self.defer_key(s.name(), seconds)
    }
    pub fn defer_key(&self, key: &str, seconds: i64) -> Result<()> {
        self.db.execute("INSERT INTO cooldown VALUES(?,?) ON CONFLICT(service) DO UPDATE SET until=max(until,excluded.until)",
            params![key,now().saturating_add(seconds.max(1))])?;
        Ok(())
    }
}
