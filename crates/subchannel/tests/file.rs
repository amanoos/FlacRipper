//! The scan file: built from a scan, written as JSON, read back and validated.

use subchannel::{
    parse_scan_file, DiscLayout, Found, Pregap, Scan, ScanFile, ScanSource, TrackScan, TrackStart,
};

fn layout() -> DiscLayout {
    DiscLayout {
        tracks: vec![
            TrackStart { number: 1, lba: 33 },
            TrackStart {
                number: 2,
                lba: 20_033,
            },
            TrackStart {
                number: 3,
                lba: 50_033,
            },
        ],
        leadout: 80_000,
    }
}

fn scan() -> Scan {
    Scan {
        tracks: vec![
            TrackScan {
                number: 1,
                pregap: Pregap::Starts(0),
                isrc: Found::Present {
                    value: "USRC17607839".into(),
                    frames: 3,
                },
            },
            TrackScan {
                number: 2,
                pregap: Pregap::Starts(19_883),
                isrc: Found::Absent,
            },
            TrackScan {
                number: 3,
                pregap: Pregap::None,
                isrc: Found::Unreliable("the frames disagree about the ISRC".into()),
            },
        ],
        mcn: Found::Present {
            value: "4006381333931".into(),
            frames: 4,
        },
        reads: 77,
    }
}

fn source() -> ScanSource {
    ScanSource {
        tool_name: "discovery".into(),
        tool_version: "0.1.0".into(),
        generated_utc: "2026-11-04T07:00:00Z".into(),
        drive_vendor: "HP".into(),
        drive_product: "DVDROM DUD1N".into(),
        drive_revision: "MDM2".into(),
        layout: "sub_only".into(),
    }
}

fn file() -> ScanFile {
    ScanFile::new(&scan(), &layout(), &source())
}

fn json() -> serde_json::Value {
    serde_json::from_str(&file().to_json()).unwrap()
}

#[test]
fn the_file_round_trips_and_says_what_it_is() {
    let text = file().to_json();
    let back = parse_scan_file(&text).unwrap();
    assert_eq!(back, file());
    let v = json();
    assert_eq!(v["schema_version"], "1.0");
    assert_eq!(v["disc"]["leadout_lba"], 80_000);
    assert_eq!(v["mcn"]["state"], "present");
    assert_eq!(v["mcn"]["evidence"], "advertised_by_disc_crc_checked");
    assert_eq!(v["tracks"][0]["pregap"]["state"], "starts");
    assert_eq!(v["tracks"][0]["pregap"]["lba"], 0);
    assert_eq!(v["tracks"][2]["isrc"]["state"], "unreliable");
    let meaning = v["meaning"].as_str().unwrap();
    assert!(meaning.contains("advertises"), "{meaning}");
    assert!(meaning.contains("not compared"), "{meaning}");
    for w in ["verified", "accurate", "correct"] {
        assert!(!meaning.contains(w), "{meaning}");
    }
}

#[test]
fn the_accessors_give_only_values_that_may_be_used() {
    let f = file();
    assert_eq!(f.isrc(1), Some("USRC17607839"));
    assert_eq!(f.isrc(2), None, "absent");
    assert_eq!(f.isrc(3), None, "unreliable");
    assert_eq!(f.mcn(), Some("4006381333931"));
    assert_eq!(f.pregap_start(1), Some(0));
    assert_eq!(f.pregap_start(2), Some(19_883));
    assert_eq!(f.pregap_start(3), None);
}

#[test]
fn a_scan_belongs_to_one_disc_only() {
    let f = file();
    let same = [(1u8, 33u32), (2, 20_033), (3, 50_033)];
    assert!(f.matches_disc(&same, 80_000).is_ok());
    assert!(f.matches_disc(&same, 80_001).is_err());
    assert!(f
        .matches_disc(&[(1, 33), (2, 20_034), (3, 50_033)], 80_000)
        .is_err());
    assert!(f.matches_disc(&[(1, 33), (2, 20_033)], 80_000).is_err());
}

fn rejected(change: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v = json();
    change(&mut v);
    parse_scan_file(&v.to_string()).expect_err("must be rejected")
}

#[test]
fn the_validator_rejects_values_that_could_not_have_been_read() {
    assert!(rejected(|v| v["schema_version"] = "9.9".into()).contains("schema_version"));
    assert!(rejected(|v| v["tracks"][0]["isrc"]["value"] = "us-rc".into()).contains("ISRC"));
    assert!(rejected(|v| v["tracks"][0]["isrc"]["frames"] = 1.into()).contains("frames"));
    assert!(rejected(|v| v["mcn"]["value"] = "4006381333932".into()).contains("catalogue"));
    assert!(rejected(|v| v["mcn"]["value"] = "0000000000000".into()).contains("catalogue"));
    assert!(rejected(|v| v["tracks"][2]["isrc"]["reason"] = "".into()).contains("reason"));
    assert!(
        rejected(|v| v["tracks"][1]["isrc"]["value"] = "USRC17607839".into()).contains("absent")
    );
    assert!(rejected(|v| v["tracks"][1]["pregap"]["lba"] = 20_033.into()).contains("pre-gap"));
    assert!(rejected(|v| v["tracks"][2]["pregap"]["state"] = "starts".into()).contains("lba"));
    assert!(rejected(|v| v["tracks"][1]["pregap"]["lba"] = 5.into()).contains("pre-gap"));
    assert!(rejected(|v| v["tracks"][1]["number"] = 7.into()).contains("track"));
    assert!(rejected(|v| v["meaning"] = "".into()).contains("meaning"));
    assert!(rejected(|v| v["layout"] = "magic".into()).contains("layout"));
}

#[test]
fn unknown_fields_and_non_json_are_errors() {
    let mut v = json();
    v["extra"] = 1.into();
    assert!(parse_scan_file(&v.to_string()).is_err());
    assert!(parse_scan_file("not json").is_err());
}
