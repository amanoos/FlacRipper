//! Every rip log committed under docs/samples must validate against the current validator, so a
//! schema change cannot silently orphan the example logs.

use secure_rip::validate_rip_log_json;

#[test]
fn committed_sample_rip_logs_validate() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/samples");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).expect("docs/samples exists") {
        let path = entry.unwrap().path();
        let is_rip_log = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".rip.json"));
        if is_rip_log {
            let text = std::fs::read_to_string(&path).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            if let Err(errors) = validate_rip_log_json(&value) {
                panic!("{} does not validate: {errors:?}", path.display());
            }
            checked += 1;
        }
    }
    assert!(checked > 0, "no sample rip log found in {}", dir.display());
}
