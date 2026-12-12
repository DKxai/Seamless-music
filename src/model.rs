use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug)]
pub struct Error(pub String);
pub type Result<T> = std::result::Result<T, Error>;
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for Error {}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Error("Không thể đọc hoặc ghi SQLite.".into())
    }
}
impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Error("Dữ liệu JSON không hợp lệ.".into())
    }
}
pub fn fail<T>(message: &str) -> Result<T> {
    Err(Error(message.into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    Spotify,
    Apple,
    Tidal,
    Youtube,
    File,
}
impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::Apple => "apple",
            Self::Tidal => "tidal",
            Self::Youtube => "youtube",
            Self::File => "file",
        }
    }
    pub fn origin(self) -> &'static str {
        match self {
            Self::Spotify => "https://api.spotify.com",
            Self::Apple => "https://api.music.apple.com",
            Self::Tidal => "https://openapi.tidal.com",
            Self::Youtube => "https://www.googleapis.com",
            Self::File => unreachable!("file playlists use SQLite"),
        }
    }
    pub fn token_env(self) -> &'static str {
        match self {
            Self::Spotify => "SPOTIFY_TOKEN",
            Self::Apple => "APPLE_DEVELOPER_TOKEN",
            Self::Tidal => "TIDAL_TOKEN",
            Self::Youtube => "GOOGLE_TOKEN",
            Self::File => unreachable!("file playlists use SQLite"),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Playlist,
    Likes,
    Artists,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub isrc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u32>,
}
impl Item {
    pub fn recording(&self) -> seamless_music::Track<'_> {
        seamless_music::Track {
            title: &self.title,
            artist: &self.artist,
            duration_ms: self.duration_ms,
            isrc: Some(&self.isrc),
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    pub source: Service,
    pub target: Service,
    pub kind: Kind,
    #[serde(default)]
    pub from_id: String,
    #[serde(default)]
    pub to_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
        && id != "."
        && id != ".."
}
impl Route {
    pub fn validate(&self) -> Result<()> {
        if self.source == Service::File && self.kind != Kind::Playlist {
            return fail("Tệp CSV chỉ dùng làm nguồn playlist.");
        }
        if self.name.len() > 600 {
            return fail("Tên playlist quá dài.");
        }
        if self.source == self.target && self.source != Service::File {
            return fail("Hãy chọn hai dịch vụ khác nhau.");
        }
        if self.target == Service::File && self.kind == Kind::Artists {
            return fail("CSV chỉ hỗ trợ bài hát.");
        }
        if self.kind == Kind::Playlist
            && (!valid_id(&self.from_id)
                || (self.target != Service::File
                    && !valid_id(&self.to_id)
                    && !(self.to_id.is_empty() && !self.name.trim().is_empty())))
        {
            return fail("Nhập ID playlist nguồn và playlist đích mà bạn sở hữu.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_ids_cannot_change_paths() {
        for value in ["", "..", "a/b", "?a", "%2f", "https://x"] {
            assert!(!valid_id(value));
        }
        assert!(valid_id("p.abc-123_4"));
    }
}
