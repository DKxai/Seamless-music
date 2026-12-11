# Seamless-music

Rust metadata matcher for cross-provider recording selection. This is a library
foundation for seamless playback, not a player or audio fingerprinting service.

Ported from [Sync-Music matcher.py](https://github.com/DKxai/Sync-Music/blob/be1d888ab8e7a63e957dff0df24bb209db465dd5/app/sync/matcher.py)
(blob `126ca0dd7487bc627b6d363a83650c1706fa4745`).
Target baseline: `773f2661ba0fc433f3b746bef6e5d0fa69cd213f`.

## Example

```rust
use seamless_music::{Track, Candidate, PreparedTrack, catalog_match, Match};

let source = Track {
    title: "Đừng Hỏi Em",
    artist: "Mỹ Tâm",
    duration_ms: Some(220_000),
    isrc: None,
};
let query = PreparedTrack::new(source);
let candidate = Candidate {
    id: "provider-track-id",
    track: Track {
        title: "Dung Hoi Em (Official Video)",
        artist: "My Tam - Topic",
        duration_ms: Some(220_100),
        isrc: None,
    },
};
if let Match::Found { id, evidence } = catalog_match(&query, [candidate]) {
    // Pass ID and evidence to the caller for its playback policy.
    println!("{id}: {evidence:?}");
}
```

Candidate IDs must be unique within a provider catalog (namespace them when
combining providers). Missing durations are represented by None or zero.

## Matching policy

1. Reject different explicit version signatures (live, acoustic, named remix,
   dated remaster, edit, cover, clean/explicit, etc.) even with matching ISRC.
2. Valid matching ISRC ranks strongest; a known duration conflict >5 seconds
   rejects the candidate. Different valid ISRCs veto metadata fallback.
3. Exact normalized title and artist set plus duration gap ≤5 seconds.
4. Accent-folded title and artist set (including Vietnamese đ→d), or a subset
   with identical primary artist, plus duration gap ≤3.5 seconds.
5. If equally strong candidates represent distinct recordings, return Ambiguous.
   Duplicate releases of the same valid ISRC are grouped; choose the nearest
   known duration then lexicographically smallest ID for deterministic results.
   If there is no ISRC, group only identical IDs.

Normalization uses Unicode NFKC, full case folding, punctuation cleanup, and
separate accent folding. Presentation-only suffixes are removed, featured
artists are merged, and known version qualifiers are compared separately.
Unknown qualifiers remain part of the title. The search helper retains version
qualifiers when constructing a provider search query. The legacy preview score
(0.55 title / 0.30 artist / 0.15 duration) is NOT a switch authorization score.

## Botkeep (2 GB RAM, 1.5 vCPU)

The library is synchronous and single-threaded; no service, database, background
workers or ML model. Compile regexes once, prepare the source once per search,
reject impossible durations before normalization, and stream candidates instead
of buffering or sorting them. Ranking state is O(1) in candidate count, plus
the current candidate/source metadata and regex state. Worst-case artist-set
comparison is quadratic in number of artists per track (normally very small).
Total memory also depends on the caller's provider payloads and concurrency.
Run builds on CI or use one build job on the server.

```sh
cargo test --locked -j 1
cargo build --release --locked -j 1
cargo run --release --locked --example benchmark -- 100000
```

## Known limits

This prioritizes avoiding a wrong recording over resolving every candidate.
A missing version label on one service and an explicit label on another can
produce a false negative. Incorrect/unlabeled metadata, localization, unusual
artist separators and unrecognized version formats may still defeat matching.
ISRC does not guarantee the audio timeline is aligned; independently check
playback offsets before seamless handoff. Thresholds are heuristics inherited
from the original matcher, not calibrated probabilities. Real provider data and
labeled benchmark pairs are needed before production deployment.
