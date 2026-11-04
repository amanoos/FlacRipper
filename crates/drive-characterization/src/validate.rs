//! Structural checks for a report's JSON, as documented in docs/drive-capability-report-schema.md.

use serde_json::Value;

use crate::report::SCHEMA_VERSION;

/// Versions this validator understands. 1.0 predates `findings`; 1.1 predates `run_status`.
const SUPPORTED_VERSIONS: [&str; 3] = ["1.0", "1.1", SCHEMA_VERSION];

const REQUIRED_KEYS: [&str; 11] = [
    "schema_version",
    "tool",
    "generated_utc",
    "system",
    "media_label",
    "drive",
    "capabilities",
    "disc",
    "command_failures",
    "not_tested",
    "redactions",
];

const EVIDENCE_STATES: [&str; 6] = [
    "confirmed",
    "advertised",
    "database",
    "disproven",
    "unknown",
    "not_tested",
];

/// Check a parsed report against the schema rules. Returns every problem found.
pub fn validate_report_json(report: &Value) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let Some(map) = report.as_object() else {
        return Err(vec!["report must be a JSON object".to_string()]);
    };

    for key in REQUIRED_KEYS {
        if !map.contains_key(key) {
            errors.push(format!("missing required key {key}"));
        }
    }
    let version = map.get("schema_version").and_then(Value::as_str);
    match version {
        Some(v) if SUPPORTED_VERSIONS.contains(&v) => {}
        Some(v) => errors.push(format!(
            "schema_version \"{v}\" is not supported (supported: {SUPPORTED_VERSIONS:?})"
        )),
        None if map.contains_key("schema_version") => {
            errors.push("schema_version must be a string".to_string())
        }
        None => {}
    }
    let has_findings = matches!(version, Some("1.1") | Some("1.2"));
    if has_findings && !map.contains_key("findings") {
        errors.push("missing required key findings".to_string());
    }
    if version == Some("1.2") {
        match map.get("run_status").and_then(Value::as_str) {
            Some("completed") | Some("cancelled") => {}
            Some(other) => errors.push(format!(
                "run_status \"{other}\" is not one of \"completed\", \"cancelled\""
            )),
            None => errors.push("missing required key run_status".to_string()),
        }
    }

    check_offset_not_overclaimed(report, &mut errors);
    walk(report, "$", &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// A published offset describes the drive model. It may only be called validated for this
/// physical drive if a measurement (`confirmed` evidence) says so.
fn check_offset_not_overclaimed(report: &Value, errors: &mut Vec<String>) {
    let fact = &report["findings"]["read_offset_lookup"];
    let claimed = fact["value"]["validated_for_physical_drive"].as_bool() == Some(true);
    if claimed && fact["evidence"] != "confirmed" {
        errors.push(
            "$.findings.read_offset_lookup: validated_for_physical_drive is true but the \
             evidence is not \"confirmed\""
                .to_string(),
        );
    }
    // A validation is only as good as the record behind it: the record and its evidence must
    // travel with the claim, and a record without the claim is a contradiction.
    let validation = &fact["value"]["validation"];
    let has_record = validation.is_object();
    let has_evidence = validation["measurements"]
        .as_array()
        .is_some_and(|e| !e.is_empty())
        && validation["record"].is_string();
    if claimed && !has_evidence {
        errors.push(
            "$.findings.read_offset_lookup: validated_for_physical_drive is true but it carries \
             no validation record with measurements"
                .to_string(),
        );
    }
    if !claimed && has_record {
        errors.push(
            "$.findings.read_offset_lookup: a validation record is present but \
             validated_for_physical_drive is not true"
                .to_string(),
        );
    }
}

fn walk(value: &Value, path: &str, errors: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(evidence) = map.get("evidence") {
                check_fact(map, evidence, path, errors);
            }
            if let Some(Value::String(raw)) = map.get("raw") {
                let is_hex = raw.len() % 2 == 0 && raw.bytes().all(|b| b.is_ascii_hexdigit());
                if !is_hex {
                    errors.push(format!("{path}.raw is not hex"));
                }
            }
            for (key, child) in map {
                walk(child, &format!("{path}.{key}"), errors);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                walk(child, &format!("{path}[{i}]"), errors);
            }
        }
        _ => {}
    }
}

fn check_fact(
    map: &serde_json::Map<String, Value>,
    evidence: &Value,
    path: &str,
    errors: &mut Vec<String>,
) {
    let state = evidence.as_str().filter(|s| EVIDENCE_STATES.contains(s));
    let Some(state) = state else {
        errors.push(format!("{path}: invalid evidence state {evidence}"));
        return;
    };
    if !map.get("source").is_some_and(Value::is_string) {
        errors.push(format!("{path}: fact has no source"));
    }
    let Some(value) = map.get("value") else {
        errors.push(format!("{path}: fact has no value"));
        return;
    };
    // "Unknown" must stay unknown: no value, or an object (an explicit unknown state or the raw
    // measurements of a test that was inconclusive), never a true/false, number or string.
    if state == "unknown" && !value.is_null() && !value.is_object() {
        errors.push(format!(
            "{path}: unknown fact must not carry a value ({value})"
        ));
    }
}
