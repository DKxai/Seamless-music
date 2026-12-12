use seamless_music::*;

const A: &str = "USABC2300001";
const B: &str = "USABC2300002";

fn track<'a>(title: &'a str, artist: &'a str, ms: Option<u32>, isrc: Option<&'a str>) -> Track<'a> {
    Track {
        title,
        artist,
        duration_ms: ms,
        isrc,
    }
}

fn song<'a>(title: &'a str, artist: &'a str) -> Track<'a> {
    track(title, artist, Some(200_000), None)
}

fn compare(a: Track<'_>, b: Track<'_>) -> Option<Evidence> {
    score(&PreparedTrack::new(a), &PreparedTrack::new(b))
}

fn candidate<'a>(id: &'a str, track: Track<'a>) -> Candidate<'a> {
    Candidate { id, track }
}

#[test]
fn unicode_normalization() {
    assert_eq!(
        normalized(" ＳＴＲＡＳＳＥ — ĐÔNG "),
        normalized("Straße Đông")
    );
    assert_eq!(normalized("Cafe\u{301}"), normalized("Café"));
}

#[test]
fn vietnamese_fold_and_topic_video() {
    assert_eq!(search_title("Đừng Hỏi Em [MV Chính Thức]"), "dung hoi em");
    assert_eq!(
        compare(
            song("Đừng Hỏi Em", "Mỹ Tâm"),
            song("Dung Hoi Em - Official Music Video", "My Tam - Topic")
        ),
        Some(Evidence::FoldedMetadata)
    );
}

#[test]
fn featuring_and_artist_order() {
    assert_eq!(
        compare(
            song("Song (feat. B & C)", "A"),
            song("Song [Official Audio]", "C; B; A")
        ),
        Some(Evidence::ExactMetadata)
    );
    assert_eq!(
        compare(song("Song", "A & B"), song("Song", "A")),
        Some(Evidence::FoldedMetadata)
    );
    assert_eq!(compare(song("Song", "A & B"), song("Song", "A & C")), None);
}

#[test]
fn valid_isrc_normalization_and_priority() {
    assert_eq!(
        compare(
            track(
                "Different title",
                "Different artist",
                None,
                Some("us-abc-23-00001")
            ),
            track("Song", "A", None, Some(A))
        ),
        Some(Evidence::Isrc)
    );
    assert_eq!(
        compare(
            track("Song", "A", Some(200000), Some(A)),
            track("Song", "A", Some(200000), Some(B))
        ),
        None
    );
}

#[test]
fn malformed_isrc_does_not_override_metadata() {
    assert_eq!(
        compare(
            track("One", "A", None, Some("unknown")),
            track("Two", "B", None, Some("unknown"))
        ),
        None
    );
}

#[test]
fn duration_boundaries() {
    let a = song("Bài hát", "A");
    for (ms, expected) in [(205000, Some(Evidence::ExactMetadata)), (205001, None)] {
        assert_eq!(compare(a, track("Bài hát", "A", Some(ms), None)), expected);
    }
    for (ms, expected) in [(203500, Some(Evidence::FoldedMetadata)), (203501, None)] {
        assert_eq!(compare(a, track("Bai hat", "A", Some(ms), None)), expected);
    }
    assert_eq!(compare(a, track("Bài hát", "A", None, None)), None);
    assert_eq!(compare(a, track("Bài hát", "A", Some(0), None)), None);
}

#[test]
fn duration_conflict_with_same_isrc() {
    assert_eq!(
        compare(
            track("Song", "A", Some(200000), Some(A)),
            track("Song", "A", Some(210000), Some(A))
        ),
        None
    );
}

#[test]
fn every_explicit_version_is_distinct_from_unqualified() {
    for suffix in [
        "Live",
        "Acoustic",
        "Remix",
        "2020 Remastered",
        "Radio Edit",
        "Extended Mix",
        "Instrumental",
        "Cover",
        "Karaoke",
        "Demo",
        "Sped Up",
        "Slowed + Reverb",
        "Clean",
        "Explicit",
        "Taylor's Version",
        "Bản phối lại",
        "Unplugged",
        "Mono",
        "Stereo",
    ] {
        let v = format!("Song ({suffix})");
        assert_eq!(compare(song("Song", "A"), song(&v, "A")), None, "{v}");
        assert_eq!(
            compare(
                track("Song", "A", None, Some(A)),
                track(&v, "A", None, Some(A))
            ),
            None,
            "{v}"
        );
    }
}

#[test]
fn distinguish_named_versions_even_if_isrc_same() {
    for (a, b) in [
        ("Song (Live at Wembley)", "Song (Live at Paris)"),
        ("Song - 2011 Remaster", "Song - 2020 Remastered"),
        ("Song [DJ A Remix]", "Song [DJ B Remix]"),
        ("Song (Clean)", "Song (Explicit)"),
        ("Song (Acoustic)", "Song (Live)"),
    ] {
        assert_eq!(
            compare(track(a, "A", None, Some(A)), track(b, "A", None, Some(A))),
            None
        );
    }
}

#[test]
fn aliases_and_stacked_labels() {
    assert_eq!(
        compare(
            song("Song (Live Version) (feat. B) [Official Video]", "A"),
            song("Song - Live", "A & B")
        ),
        Some(Evidence::ExactMetadata)
    );
    assert_eq!(
        compare(
            song("Song (2020 Remastered)", "A"),
            song("Song - 2020 Remaster", "A")
        ),
        Some(Evidence::ExactMetadata)
    );
    assert_eq!(search_title("Song (Live) [Official Audio]"), "song live");
}

#[test]
fn do_not_remove_words_from_real_title_or_unknown_suffix() {
    assert_eq!(
        compare(song("Live Forever", "A"), song("Forever", "A")),
        None
    );
    assert_eq!(
        compare(song("Song (Part II)", "A"), song("Song", "A")),
        None
    );
}

#[test]
fn ambiguity_and_duplicate_recordings() {
    let a = PreparedTrack::new(song("Song", "A"));
    let first = candidate("1", track("Song", "A", Some(200000), Some(A)));
    let second = candidate("2", track("Song", "A", Some(200010), Some(B)));
    assert_eq!(catalog_match(&a, [first, second]), Match::Ambiguous);
    assert_eq!(catalog_match(&a, [second, first]), Match::Ambiguous);
    let duplicate = candidate("3", track("Song", "A", Some(200001), Some(A)));
    assert_eq!(
        catalog_match(&a, [duplicate, first]),
        Match::Found {
            id: "1",
            evidence: Evidence::ExactMetadata
        }
    );
    assert_eq!(
        catalog_match(
            &a,
            [
                candidate("1", song("Song", "A")),
                candidate("2", song("Song", "A"))
            ]
        ),
        Match::Ambiguous
    );
}

#[test]
fn stronger_evidence_resets_ambiguity() {
    let a = PreparedTrack::new(track("Song", "A", Some(200000), Some(A)));
    let candidates = [
        candidate("1", song("Song", "A")),
        candidate("2", song("Song", "A")),
        candidate("3", track("Song", "A", Some(200000), Some(A))),
    ];
    assert_eq!(
        catalog_match(&a, candidates),
        Match::Found {
            id: "3",
            evidence: Evidence::Isrc
        }
    );
    assert_eq!(
        catalog_match(&a, candidates.into_iter().rev()),
        Match::Found {
            id: "3",
            evidence: Evidence::Isrc
        }
    );
}

#[test]
fn empty_and_missing_metadata() {
    let a = PreparedTrack::new(song("Song", "A"));
    assert_eq!(catalog_match(&a, []), Match::NotFound);
    assert_eq!(
        catalog_match(&a, [candidate("1", song("", "A"))]),
        Match::Insufficient
    );
    assert_eq!(
        catalog_match(&a, [candidate("1", song("Song", ""))]),
        Match::Insufficient
    );
}

#[test]
fn preview_score_port() {
    assert_eq!(preview_score(song("Song", "A"), song("Song", "A")), 1.0);
    assert_eq!(preview_score(song("Song", "A"), song("Other", "A")), 0.45);
}

#[test]
fn presentation_dash_and_unknown_label_do_not_hide_versions() {
    assert_eq!(
        compare(song("Song", "A"), song("Song-Official Video", "A")),
        Some(Evidence::ExactMetadata)
    );
    assert_eq!(
        compare(
            track("Song (Live) (Anniversary Edition)", "A", None, Some(A)),
            track("Song (Anniversary Edition)", "A", None, Some(A))
        ),
        None
    );
}

#[test]
fn duration_precheck_preserves_missing_duration_isrc() {
    let a = PreparedTrack::new(track("Song", "A", None, Some(A)));
    assert_eq!(
        catalog_match(&a, [candidate("1", track("Song", "A", None, Some(A)))]),
        Match::Found {
            id: "1",
            evidence: Evidence::Isrc
        }
    );
    assert_eq!(
        catalog_match(&a, [candidate("1", song("Song", "A"))]),
        Match::Insufficient
    );
}
