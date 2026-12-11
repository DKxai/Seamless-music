//! Conservative cross-provider recording matching. Metadata only: not audio fingerprinting.
use regex::Regex;
use std::sync::OnceLock;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

#[derive(Debug, Clone, Copy)]
pub struct Track<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub duration_ms: Option<u32>,
    pub isrc: Option<&'a str>,
}

#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a> {
    pub id: &'a str,
    pub track: Track<'a>,
}

/// Full Unicode case folding and compatibility normalization, without accent removal.
pub fn normalized(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut space = false;
    for c in value.nfkc().case_fold().nfkc() {
        if c.is_alphanumeric() || c == '_' || is_combining_mark(c) {
            if space && !out.is_empty() {
                out.push(' ');
            }
            out.push(c);
            space = false;
        } else {
            space = true;
        }
    }
    out
}

fn fold(value: &str) -> String {
    value
        .nfd()
        .filter(|&c| !is_combining_mark(c))
        .map(|c| if c == 'đ' { 'd' } else { c })
        .collect()
}

/// Legacy UI preview score; never use this to authorize a playback switch.
pub fn preview_score(a: Track<'_>, b: Track<'_>) -> f64 {
    let title = normalized(a.title);
    let artist = normalized(a.artist);
    let mut score = 0;
    if !title.is_empty() && title == normalized(b.title) {
        score += 55;
    }
    if !artist.is_empty() && artist == normalized(b.artist) {
        score += 30;
    }
    if gap(a.duration_ms, b.duration_ms).is_some_and(|d| d <= 2500) {
        score += 15;
    }
    f64::from(score) / 100.0
}

fn gap(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    match (a, b) {
        (Some(a), Some(b)) if a > 0 && b > 0 => Some(a.abs_diff(b)),
        _ => None,
    }
}

fn canonical_isrc(value: Option<&str>) -> Option<String> {
    let s: String = value?
        .chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let b = s.as_bytes();
    if b.len() == 12
        && b[..2].iter().all(u8::is_ascii_alphabetic)
        && b[2..5].iter().all(u8::is_ascii_alphanumeric)
        && b[5..].iter().all(u8::is_ascii_digit)
    {
        Some(s)
    } else {
        None
    }
}

fn bracket_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*(?:\(([^()]*)\)|\[([^\[\]]*)\])\s*$").unwrap())
}

fn dash_suffix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*[-–—|]\s*([^-–—|]+)\s*$").unwrap())
}

fn feature_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(?:ft\.?|feat\.?|featuring)\s+(.+)$").unwrap())
}

fn artist_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\s*[,;]\s*|\s+(?:&|x|ft\.?|feat\.?|featuring)\s+").unwrap())
}

fn topic_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\s+-\s+topic\s*$").unwrap())
}

fn video_label(s: &str) -> bool {
    matches!(
        s,
        "official video"
            | "official music video"
            | "official audio"
            | "official lyric video"
            | "music video"
            | "lyric video"
            | "lyrics"
            | "mv chinh thuc"
            | "video chinh thuc"
            | "official m v"
    )
}

/// Only explicit suffixes count as version qualifiers, never words inside a normal title.
/// Preserve descriptors and years rather than conflating two different remixes/live shows.
fn version(s: &str) -> Option<String> {
    let canonical = match s {
        "live version" => "live",
        "acoustic version" => "acoustic",
        "instrumental version" => "instrumental",
        "original version" | "studio version" | "original mix" => "studio",
        "remastered" | "remaster version" => "remaster",
        "sped up version" | "speed up" => "sped up",
        "slowed down" | "slowed version" => "slowed",
        _ => s,
    };
    let keywords = [
        "live",
        "acoustic",
        "remix",
        "mix",
        "remaster",
        "remastered",
        "edit",
        "version",
        "instrumental",
        "karaoke",
        "cover",
        "demo",
        "rework",
        "re recording",
        "rerecorded",
        "rerecording",
        "sped up",
        "speed up",
        "slowed",
        "nightcore",
        "radio",
        "extended",
        "clean",
        "explicit",
        "mono",
        "stereo",
        "unplugged",
        "orchestral",
        "session",
        "alternate",
        "taylor s version",
        "truc tiep",
        "khong loi",
        "phoi lai",
        "ban live",
        "ban acoustic",
        "ban goc",
        "ban thu am lai",
        "studio",
        "reverb",
        "8d",
    ];
    let padded = format!(" {canonical} ");
    if keywords.iter().any(|k| {
        padded.match_indices(k).any(|(i, _)| {
            padded.as_bytes()[i - 1] == b' ' && padded.as_bytes()[i + k.len()] == b' '
        })
    }) {
        // Normalize remastered/remaster spelling, retain year and any other qualifier.
        Some(
            canonical
                .split_whitespace()
                .map(|w| if w == "remastered" { "remaster" } else { w })
                .collect::<Vec<_>>()
                .join(" "),
        )
    } else {
        None
    }
}

struct TitleParts {
    base: String,
    features: Vec<String>,
    versions: Vec<String>,
}

fn title_parts(title: &str, strip_versions: bool) -> TitleParts {
    let text: String = title.nfkc().collect();
    let mut remaining = text.trim();
    let mut features = Vec::new();
    let mut versions = Vec::new();
    let mut unknown = Vec::new();
    while let Some(caps) = bracket_suffix_re()
        .captures(remaining)
        .or_else(|| dash_suffix_re().captures(remaining))
    {
        let whole = caps.get(0).unwrap();
        let base = remaining[..whole.start()].trim();
        if base.is_empty() {
            break;
        }
        let label = (1..=3).find_map(|i| caps.get(i)).unwrap().as_str().trim();
        let norm = fold(&normalized(label));
        if video_label(&norm) {
            // Presentation-only label.
        } else if let Some(c) = feature_re().captures(label) {
            features.push(c.get(1).unwrap().as_str().to_owned());
        } else if let Some(v) = strip_versions.then(|| version(&norm)).flatten() {
            versions.push(v);
        } else {
            // Unknown suffix is significant. In match mode retain it while
            // checking earlier suffixes for explicit recording versions.
            if !strip_versions {
                break;
            }
            unknown.push(remaining[whole.start()..].to_owned());
        }
        remaining = base;
    }
    features.reverse();
    versions.sort_unstable();
    versions.dedup();
    let mut base = remaining.to_owned();
    for suffix in unknown.into_iter().rev() {
        base.push_str(&suffix);
    }
    TitleParts {
        base,
        features,
        versions,
    }
}

pub fn catalog_title(title: &str) -> String {
    title_parts(title, false).base
}
pub fn search_title(title: &str) -> String {
    fold(&normalized(&catalog_title(title)))
}

fn artists(value: &str) -> impl Iterator<Item = String> + '_ {
    artist_re()
        .split(value)
        .map(|a| normalized(&topic_re().replace(a, "")))
        .filter(|a| !a.is_empty())
}

fn unique_push(list: &mut Vec<String>, item: String) {
    if !item.is_empty() && !list.contains(&item) {
        list.push(item);
    }
}

#[derive(Debug, Clone)]
pub struct PreparedTrack {
    title: String,
    folded_title: String,
    artists: Vec<String>,
    folded_artists: Vec<String>,
    versions: Vec<String>,
    duration_ms: Option<u32>,
    isrc: Option<String>,
}

impl PreparedTrack {
    pub fn new(track: Track<'_>) -> Self {
        let parts = title_parts(track.title, true);
        let title = normalized(&parts.base);
        let folded_title = fold(&title);
        let mut names = Vec::new();
        for a in artists(track.artist).chain(parts.features.iter().flat_map(|s| artists(s))) {
            unique_push(&mut names, a);
        }
        let mut folded_artists = Vec::new();
        for a in &names {
            unique_push(&mut folded_artists, fold(a));
        }
        Self {
            title,
            folded_title,
            artists: names,
            folded_artists,
            versions: parts.versions,
            duration_ms: track.duration_ms,
            isrc: canonical_isrc(track.isrc),
        }
    }
}

fn subset(a: &[String], b: &[String]) -> bool {
    a.iter().all(|x| b.contains(x))
}
fn same_set(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && subset(a, b)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    FoldedMetadata,
    ExactMetadata,
    Isrc,
}

/// Strict matching tiers. Incompatible explicit versions are rejected even when ISRC agrees.
pub fn score(a: &PreparedTrack, b: &PreparedTrack) -> Option<Evidence> {
    if a.versions != b.versions {
        return None;
    }
    let duration_gap = gap(a.duration_ms, b.duration_ms);
    if let (Some(a), Some(b)) = (&a.isrc, &b.isrc) {
        return if a == b && duration_gap.map_or(true, |d| d <= 5000) {
            Some(Evidence::Isrc)
        } else {
            None
        };
    }
    let d = duration_gap?;
    if a.title.is_empty() || b.title.is_empty() || a.artists.is_empty() || b.artists.is_empty() {
        return None;
    }
    if a.title == b.title && same_set(&a.artists, &b.artists) && d <= 5000 {
        return Some(Evidence::ExactMetadata);
    }
    if d <= 3500
        && a.folded_title == b.folded_title
        && (same_set(&a.folded_artists, &b.folded_artists)
            || (a.folded_artists.first() == b.folded_artists.first()
                && (subset(&a.folded_artists, &b.folded_artists)
                    || subset(&b.folded_artists, &a.folded_artists))))
    {
        return Some(Evidence::FoldedMetadata);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match<'a> {
    Found { id: &'a str, evidence: Evidence },
    NotFound,
    Insufficient,
    Ambiguous,
}

#[derive(PartialEq, Eq)]
enum Recording<'a> {
    Isrc(String),
    Id(&'a str),
}

/// Single pass, constant ranking storage. An iterator need not materialize the whole catalog.
/// Candidates with equal strongest evidence but different recording identities are ambiguous.
pub fn catalog_match<'a>(
    source: &PreparedTrack,
    candidates: impl IntoIterator<Item = Candidate<'a>>,
) -> Match<'a> {
    let mut seen = false;
    let mut best: Option<(Evidence, Recording<'a>, &'a str, u32)> = None;
    let mut ambiguous = false;
    for c in candidates {
        seen = true;
        if c.id.is_empty() {
            continue;
        }
        // Reject impossible durations before allocating/normalizing metadata.
        let distance = gap(source.duration_ms, c.track.duration_ms);
        if distance.is_some_and(|d| d > 5000) || (distance.is_none() && source.isrc.is_none()) {
            continue;
        }
        let target = PreparedTrack::new(c.track);
        let Some(evidence) = score(source, &target) else {
            continue;
        };
        if best.as_ref().is_some_and(|(e, ..)| *e > evidence) {
            continue;
        }
        let d = distance.unwrap_or(u32::MAX);
        let identity = target
            .isrc
            .map(Recording::Isrc)
            .unwrap_or(Recording::Id(c.id));
        match best.as_mut() {
            Some((e, recording, id, distance)) if *e == evidence => {
                if *recording != identity {
                    ambiguous = true;
                } else if (d, c.id) < (*distance, *id) {
                    *id = c.id;
                    *distance = d;
                }
            }
            _ => {
                best = Some((evidence, identity, c.id, d));
                ambiguous = false;
            }
        }
    }
    match best {
        Some(_) if ambiguous => Match::Ambiguous,
        Some((evidence, _, id, _)) => Match::Found { id, evidence },
        None if seen => Match::Insufficient,
        None => Match::NotFound,
    }
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn validates_isrc_structure() {
        assert_eq!(
            canonical_isrc(Some("VN-ABC-25-12345")).as_deref(),
            Some("VNABC2512345")
        );
        assert!(canonical_isrc(Some("123456789012")).is_none());
        assert!(canonical_isrc(Some("USABC230000X")).is_none());
        assert!(canonical_isrc(None).is_none());
    }

    #[test]
    fn version_parser_prefers_trailing_brackets_over_internal_dashes() {
        let p = title_parts("Song-Title (Live)", true);
        assert_eq!(normalized(&p.base), "song title");
        assert_eq!(p.versions, ["live"]);
    }

    #[test]
    fn artist_names_deduplicate_after_normalization() {
        let p = PreparedTrack::new(Track {
            title: "Song (feat. B)",
            artist: "A, B, B - Topic",
            duration_ms: None,
            isrc: None,
        });
        assert_eq!(p.artists, ["a", "b"]);
    }
}
