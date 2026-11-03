//! Structural and consistency checks for a rip log's JSON, as documented in
//! docs/rip-log-schema.md.

use serde_json::Value;

use crate::log::{SCHEMA_VERSION, SCHEMA_VERSION_FLAC};

const REQUIRED_KEYS: [&str; 15] = [
    "schema_version",
    "run_status",
    "stop_reason",
    "tool",
    "generated_utc",
    "system",
    "media_label",
    "drive",
    "track",
    "offset",
    "settings",
    "result",
    "output",
    "external_verification",
    "notes",
];

const RUN_STATUSES: [&str; 3] = ["completed", "cancelled", "output_failed"];
const TRACK_STATUSES: [&str; 4] = ["secure", "secure_after_retries", "uncertain", "incomplete"];
const OUTCOMES: [&str; 4] = ["verified", "inconsistent", "unconfirmed", "unreadable"];
const EVIDENCE_STATES: [&str; 6] = [
    "confirmed",
    "advertised",
    "database",
    "disproven",
    "unknown",
    "not_tested",
];

/// Check a parsed rip log. Returns every problem found.
pub fn validate_rip_log_json(log: &Value) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let Some(map) = log.as_object() else {
        return Err(vec!["rip log must be a JSON object".to_string()]);
    };
    for key in REQUIRED_KEYS {
        if !map.contains_key(key) {
            errors.push(format!("missing required key {key}"));
        }
    }
    let version = map.get("schema_version").and_then(Value::as_str);
    if version != Some(SCHEMA_VERSION) && version != Some(SCHEMA_VERSION_FLAC) {
        errors.push(format!(
            "schema_version must be \"{SCHEMA_VERSION}\" or \"{SCHEMA_VERSION_FLAC}\""
        ));
    }
    if map.contains_key("flac") {
        if version != Some(SCHEMA_VERSION_FLAC) {
            errors.push(format!(
                "a flac block needs schema_version \"{SCHEMA_VERSION_FLAC}\""
            ));
        }
        check_flac(log, &mut errors);
    }
    let run_status = map.get("run_status").and_then(Value::as_str);
    if !run_status.is_some_and(|s| RUN_STATUSES.contains(&s)) {
        errors.push(format!("run_status must be one of {RUN_STATUSES:?}"));
    }

    check_offset(log, &mut errors);
    check_external_verification(log, &mut errors);
    check_result(log, run_status, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// An offset describes the output alignment; this module cannot measure it, so it is never
/// validated here.
fn check_offset(log: &Value, errors: &mut Vec<String>) {
    if log["offset"]["validated_for_physical_drive"].as_bool() != Some(false) {
        errors.push(
            "$.offset.validated_for_physical_drive must be false: this module does not measure \
             the offset"
                .to_string(),
        );
    }
    if !log["offset"]["samples"].is_i64() {
        errors.push("$.offset.samples must be an integer".to_string());
    }
}

/// Repeat reads are not a database check, so this must never read as confirmed.
fn check_external_verification(log: &Value, errors: &mut Vec<String>) {
    let fact = &log["external_verification"];
    let state = fact["evidence"].as_str();
    if !state.is_some_and(|s| EVIDENCE_STATES.contains(&s)) {
        errors.push("$.external_verification: invalid evidence state".to_string());
    }
    if state == Some("confirmed") {
        errors.push(
            "$.external_verification must not be \"confirmed\": no database check is part of \
             this module"
                .to_string(),
        );
    }
    if !fact["source"].is_string() {
        errors.push("$.external_verification: fact has no source".to_string());
    }
}

/// The decode-back result must follow from the hashes: `passed` only with equal hashes, and the
/// encoded PCM must be the PCM in the output block.
fn check_flac(log: &Value, errors: &mut Vec<String>) {
    let flac = &log["flac"];
    let is_hash = |v: &Value| {
        v.as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    if !is_hash(&flac["source_sha256"]) {
        errors.push("$.flac.source_sha256 must be a 64-digit hexadecimal SHA-256".to_string());
    } else if flac["source_sha256"] != log["output"]["sha256"] {
        errors.push("$.flac.source_sha256 must equal $.output.sha256".to_string());
    }
    for key in ["file", "encoder", "meaning"] {
        if !flac[key].is_string() {
            errors.push(format!("$.flac.{key} is missing"));
        }
    }
    if !flac["pcm_kept"].is_boolean() {
        errors.push("$.flac.pcm_kept must be true or false".to_string());
    }
    match flac["decode_back"].as_str() {
        Some("passed") => {
            if !is_hash(&flac["decoded_sha256"]) || flac["decoded_sha256"] != flac["source_sha256"]
            {
                errors.push(
                    "$.flac.decode_back is \"passed\" but decoded_sha256 does not equal source_sha256"
                        .to_string(),
                );
            }
            if !flac["decoder"].is_string() {
                errors.push("$.flac.decoder is missing for a passed check".to_string());
            }
            if !flac["error"].is_null() {
                errors.push("$.flac.error must be empty when the check passed".to_string());
            }
        }
        Some("failed") => {
            if !flac["error"].is_string() {
                errors.push("$.flac.error must say why the check failed".to_string());
            }
            if !flac["decoded_sha256"].is_null() && flac["decoded_sha256"] == flac["source_sha256"]
            {
                errors
                    .push("$.flac.decode_back is \"failed\" but the hashes are equal".to_string());
            }
            if flac["pcm_kept"].as_bool() == Some(false) {
                errors.push("$.flac.pcm_kept must be true after a failed check".to_string());
            }
        }
        _ => errors.push("$.flac.decode_back must be \"passed\" or \"failed\"".to_string()),
    }
}

fn check_result(log: &Value, run_status: Option<&str>, errors: &mut Vec<String>) {
    let result = &log["result"];
    let status = result["status"].as_str();
    if !status.is_some_and(|s| TRACK_STATUSES.contains(&s)) {
        errors.push(format!("$.result.status must be one of {TRACK_STATUSES:?}"));
    }
    if !result["status_meaning"].is_string() {
        errors.push("$.result.status_meaning is missing".to_string());
    }

    let counts = &result["counts"];
    let field = |name: &str| counts[name].as_u64();
    let names = [
        "expected",
        "verified_clean",
        "verified_after_retries",
        "inconsistent",
        "unconfirmed",
        "unreadable",
    ];
    let values: Vec<Option<u64>> = names.iter().map(|n| field(n)).collect();
    if values.iter().any(Option::is_none) {
        errors.push("$.result.counts must hold non-negative integers for every count".to_string());
        return;
    }
    let v: Vec<u64> = values.into_iter().flatten().collect();
    let (expected, processed) = (v[0], v[1..].iter().sum::<u64>());
    if processed > expected {
        errors.push(format!(
            "$.result.counts: {processed} sectors accounted for but only {expected} expected"
        ));
    }
    if run_status == Some("completed") && processed != expected {
        errors.push(format!(
            "$.result.counts: the run completed but {processed} of {expected} sectors are \
             accounted for"
        ));
    }
    if expected != log["settings"]["read_sectors"].as_u64().unwrap_or(u64::MAX) {
        errors.push("$.result.counts.expected does not match $.settings.read_sectors".to_string());
    }

    // A clean status must not hide problems.
    let problems = v[3] + v[4] + v[5];
    match status {
        Some("secure") if problems > 0 || v[2] > 0 || run_status != Some("completed") => errors
            .push("$.result.status \"secure\" contradicts the counts or the run status".into()),
        Some("secure_after_retries") if problems > 0 || run_status != Some("completed") => errors
            .push(
                "$.result.status \"secure_after_retries\" contradicts the counts or run status"
                    .into(),
            ),
        Some("uncertain") if v[4] + v[5] > 0 || run_status != Some("completed") => errors
            .push("$.result.status \"uncertain\" contradicts the counts or the run status".into()),
        _ => {}
    }

    // Every non-clean sector is listed, with a known outcome, inside the track.
    let first = log["settings"]["read_first_lba"].as_u64();
    let last = first.map(|f| f + expected.saturating_sub(1));
    let issues = result["issues"].as_array();
    let Some(issues) = issues else {
        errors.push("$.result.issues must be a list".to_string());
        return;
    };
    let mut by_outcome = [0u64; 4];
    for (i, issue) in issues.iter().enumerate() {
        let outcome = issue["outcome"].as_str();
        match outcome.and_then(|o| OUTCOMES.iter().position(|k| *k == o)) {
            Some(at) => by_outcome[at] += 1,
            None => errors.push(format!(
                "$.result.issues[{i}].outcome is not a known outcome"
            )),
        }
        match (issue["lba"].as_u64(), first, last) {
            (Some(lba), Some(f), Some(l)) if (f..=l).contains(&lba) => {}
            _ => errors.push(format!(
                "$.result.issues[{i}].lba is outside the sectors read"
            )),
        }
    }
    if by_outcome[0] != v[2] {
        errors.push("$.result.issues: verified entries do not match verified_after_retries".into());
    }
    for (at, name) in [(1, "inconsistent"), (2, "unconfirmed"), (3, "unreadable")] {
        if by_outcome[at] != v[at + 2] {
            errors.push(format!(
                "$.result.issues: {name} entries do not match the {name} count"
            ));
        }
    }
}
