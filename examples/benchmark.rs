use seamless_music::{catalog_match, Candidate, PreparedTrack, Track};
use std::{hint::black_box, time::Instant};

fn main() {
    let count = std::env::args()
        .nth(1)
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(100_000);
    let source = Track {
        title: "Đừng Hỏi Em",
        artist: "Mỹ Tâm",
        duration_ms: Some(220_000),
        isrc: None,
    };
    let target = PreparedTrack::new(source);
    let start = Instant::now();
    let result = catalog_match(
        &target,
        (0..count).map(|i| Candidate {
            id: if i + 1 == count { "match" } else { "nonmatch" },
            track: if i + 1 == count {
                source
            } else {
                Track {
                    title: "Bài hát khác (2020 Remaster)",
                    ..source
                }
            },
        }),
    );
    println!(
        "{count} candidates in {:?}: {:?}",
        start.elapsed(),
        black_box(result)
    );
}
