//! The tags written into the FLAC file.

use std::fs;

use claxon::FlacReader;
use flac_output::{encode_and_verify, rip_tags, standard_tags, EncodeOptions};

/// The phrase for a rip that was compared with no database.
const NONE: &str = "no database was consulted";

fn encode_with_tags(name: &str, tags: Vec<(String, String)>) -> Vec<(String, String)> {
    let dir = std::env::temp_dir().join(format!("flac-output-tags-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("in.pcm"), [0u8; 2352]).unwrap();
    let opts = EncodeOptions {
        tags,
        ..EncodeOptions::default()
    };
    encode_and_verify(&dir.join("in.pcm"), &dir.join("o.flac"), &opts).unwrap();
    let reader = FlacReader::open(dir.join("o.flac")).unwrap();
    let found = reader
        .tags()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let _ = fs::remove_dir_all(&dir);
    found
}

fn value<'a>(tags: &'a [(String, String)], key: &str) -> &'a str {
    tags.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
        .unwrap_or_else(|| panic!("tag {key} missing from {tags:?}"))
}

#[test]
fn the_standard_tags_are_stored_and_read_back() {
    let tags = standard_tags(4, "discovery 0.1.0", "secure", None, false, NONE);
    let found = encode_with_tags("standard", tags);
    assert_eq!(value(&found, "TRACKNUMBER"), "4");
    assert_eq!(value(&found, "ENCODER"), "discovery 0.1.0");
    let comment = value(&found, "COMMENT");
    assert!(comment.contains("rip status secure"), "{comment}");
    assert!(comment.contains("no database was consulted"), "{comment}");
    assert!(comment.contains("no sample offset applied"), "{comment}");
}

#[test]
fn only_the_three_listed_tags_are_written() {
    let tags = standard_tags(1, "discovery 0.1.0", "secure", None, false, NONE);
    let keys: Vec<&str> = tags.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["TRACKNUMBER", "ENCODER", "COMMENT"]);
}

#[test]
fn an_applied_offset_is_described_as_unvalidated() {
    let tags = standard_tags(
        2,
        "discovery 0.1.0",
        "secure_after_retries",
        Some(6),
        false,
        NONE,
    );
    let comment = value(&tags, "COMMENT");
    assert!(comment.contains("sample offset 6 applied"), "{comment}");
    assert!(comment.contains("not validated"), "{comment}");
    assert!(comment.contains("secure_after_retries"), "{comment}");
}

#[test]
fn no_tag_claims_verification_or_accuracy() {
    // What the databases said, as the rip log words it. "AccurateRip" is a name, not a claim.
    let databases = [
        NONE,
        "CTDB matched (confidence 766)",
        "AccurateRip matched (v2 checksum, confidence 5)",
        "AccurateRip consulted, no match; CTDB consulted, disc not in the database",
    ];
    for status in ["secure", "secure_after_retries", "uncertain", "incomplete"] {
        for offset in [None, Some(0), Some(-12), Some(6)] {
            for validated in [false, true] {
                for database in databases {
                    let tags =
                        standard_tags(3, "discovery 0.1.0", status, offset, validated, database);
                    for (key, text) in tags {
                        let lower = text.to_lowercase().replace("accuraterip", "");
                        for word in ["verified", "accurate", "perfect", "bit-perfect"] {
                            assert!(!lower.contains(word), "{key} says {word}: {text}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_comment_states_what_the_databases_said() {
    for database in [
        "CTDB matched (confidence 766)",
        "AccurateRip consulted, no match",
    ] {
        let tags = rip_tags("discovery 0.1.0", "secure", Some(6), false, database);
        let comment = value(&tags, "COMMENT");
        assert!(comment.contains(database), "{comment}");
        assert!(!comment.contains("no database"), "{comment}");
    }
}

#[test]
fn rip_tags_are_the_encoder_and_the_comment_only() {
    let tags = rip_tags("discovery 0.1.0", "secure", None, false, NONE);
    let keys: Vec<&str> = tags.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["ENCODER", "COMMENT"]);
}

#[test]
fn a_validated_offset_is_described_as_validated_for_this_drive_with_its_record() {
    let tags = standard_tags(2, "discovery 0.1.0", "secure", Some(6), true, NONE);
    let comment = value(&tags, "COMMENT");
    assert!(comment.contains("sample offset 6 applied"), "{comment}");
    assert!(comment.contains("validated for this drive"), "{comment}");
    assert!(comment.contains("docs/offset-validation.md"), "{comment}");
    assert!(!comment.contains("not validated"), "{comment}");
}

#[test]
fn no_offset_is_never_described_as_validated() {
    let tags = standard_tags(2, "discovery 0.1.0", "secure", None, true, NONE);
    let comment = value(&tags, "COMMENT");
    assert!(comment.contains("no sample offset applied"), "{comment}");
    assert!(!comment.contains("validated for"), "{comment}");
}
