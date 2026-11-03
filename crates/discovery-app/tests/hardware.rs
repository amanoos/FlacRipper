//! Runs the real `discovery report` against a drive. Run with:
//!   cargo test -p discovery-app --features hardware -- --ignored --test-threads=1
//! The drive letter comes from FLAC_DRIVE (default G). Takes several seconds because reading
//! CD-Text is slow on some drives.
#![cfg(all(windows, feature = "hardware"))]

use std::process::Command;

use drive_characterization::validate_report_json;
use serde_json::Value;

#[test]
#[ignore = "needs an optical drive"]
fn report_smoke_writes_valid_json_and_markdown_without_the_serial_number() {
    let drive = std::env::var("FLAC_DRIVE").unwrap_or_else(|_| "G".to_string());
    let dir = std::env::temp_dir().join(format!("flacripper-report-smoke-{}", std::process::id()));

    let out = Command::new(env!("CARGO_BIN_EXE_discovery"))
        .args([
            "report",
            "--drive",
            &drive,
            "--media",
            "hardware smoke test",
        ])
        .arg("--out")
        .arg(&dir)
        .output()
        .expect("run discovery report");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut json_text = None;
    let mut markdown = None;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        match path.extension().and_then(|e| e.to_str()) {
            Some("json") => json_text = Some(std::fs::read_to_string(&path).unwrap()),
            Some("md") => markdown = Some(std::fs::read_to_string(&path).unwrap()),
            _ => {}
        }
    }
    let json: Value = serde_json::from_str(&json_text.expect("a .json report")).unwrap();
    let markdown = markdown.expect("a .md report");

    assert_eq!(validate_report_json(&json), Ok(()));
    assert_eq!(json["media_label"], "hardware smoke test");
    assert!(json["drive"]["identity"]["value"]["revision"].is_string());
    assert!(json["drive"]["windows_driver"]["value"]["version"].is_string());
    assert!(markdown.contains("## Not tested"));

    // The drive serial number feature, if the drive reports one, must be all zeros.
    let features = json["capabilities"]["configuration"]["value"]["features"]
        .as_array()
        .expect("features");
    for f in features.iter().filter(|f| f["code"] == 0x0108) {
        let data = f["data"].as_str().unwrap();
        assert!(
            data.bytes().all(|b| b == b'0'),
            "serial not redacted: {data}"
        );
        assert!(!json["redactions"].as_array().unwrap().is_empty());
    }

    std::fs::remove_dir_all(&dir).unwrap();
}
