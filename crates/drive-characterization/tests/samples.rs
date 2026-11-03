//! Every report committed under docs/samples must validate against the current validator, so a
//! schema change cannot silently orphan the example reports.

use drive_characterization::validate_report_json;

#[test]
fn committed_sample_reports_validate() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/samples");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).expect("docs/samples exists") {
        let path = entry.unwrap().path();
        // Rip logs (`*.rip.json`) have their own schema and are checked by the secure-rip crate.
        let is_report = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".json") && !n.ends_with(".rip.json"));
        if is_report {
            let text = std::fs::read_to_string(&path).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            if let Err(errors) = validate_report_json(&value) {
                panic!("{} does not validate: {errors:?}", path.display());
            }
            checked += 1;
        }
    }
    assert!(checked > 0, "no sample report found in {}", dir.display());
}
