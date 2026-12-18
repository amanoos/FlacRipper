//! Structural and consistency checks for a rip log's JSON, as documented in
//! docs/rip-log-schema.md.

use serde_json::Value;

use crate::log::{
    SCHEMA_VERSION, SCHEMA_VERSION_ACCURATERIP, SCHEMA_VERSION_COVER, SCHEMA_VERSION_CTDB,
    SCHEMA_VERSION_CUE, SCHEMA_VERSION_FLAC, SCHEMA_VERSION_METADATA,
    SCHEMA_VERSION_OFFSET_VALIDATION, SCHEMA_VERSION_SUBCHANNEL,
};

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

const RUN_STATUSES: [&str; 4] = ["completed", "cancelled", "timed_out", "output_failed"];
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
    let versions = [
        SCHEMA_VERSION,
        SCHEMA_VERSION_FLAC,
        SCHEMA_VERSION_ACCURATERIP,
        SCHEMA_VERSION_CTDB,
        SCHEMA_VERSION_OFFSET_VALIDATION,
        SCHEMA_VERSION_METADATA,
        SCHEMA_VERSION_CUE,
        SCHEMA_VERSION_COVER,
        SCHEMA_VERSION_SUBCHANNEL,
    ];
    if !version.is_some_and(|v| versions.contains(&v)) {
        errors.push(format!("schema_version must be one of {versions:?}"));
    }
    let at_least = |first: &str| {
        let from = versions.iter().position(|v| *v == first);
        let at = versions.iter().position(|v| Some(*v) == version);
        matches!((from, at), (Some(f), Some(a)) if a >= f)
    };
    if map.contains_key("flac") {
        if !at_least(SCHEMA_VERSION_FLAC) {
            errors.push(format!(
                "a flac block needs schema_version \"{SCHEMA_VERSION_FLAC}\" or later"
            ));
        }
        check_flac(log, &mut errors);
    }
    if map.contains_key("accuraterip") {
        if !at_least(SCHEMA_VERSION_ACCURATERIP) {
            errors.push(format!(
                "an accuraterip block needs schema_version \"{SCHEMA_VERSION_ACCURATERIP}\" or later"
            ));
        }
        check_accuraterip(log, &mut errors);
    }
    if map.contains_key("ctdb") {
        if !at_least(SCHEMA_VERSION_CTDB) {
            errors.push(format!(
                "a ctdb block needs schema_version \"{SCHEMA_VERSION_CTDB}\""
            ));
        }
        check_ctdb(log, &mut errors);
    }
    if map.contains_key("accuraterip") || map.contains_key("ctdb") {
        check_database_evidence(log, &mut errors);
    }
    if log["offset"]
        .get("validation")
        .is_some_and(|v| !v.is_null())
        && !at_least(SCHEMA_VERSION_OFFSET_VALIDATION)
    {
        errors.push(format!(
            "an offset validation needs schema_version \"{SCHEMA_VERSION_OFFSET_VALIDATION}\""
        ));
    }
    if map.contains_key("metadata") {
        if !at_least(SCHEMA_VERSION_METADATA) {
            errors.push(format!(
                "a metadata block needs schema_version \"{SCHEMA_VERSION_METADATA}\""
            ));
        }
        check_metadata(log, &mut errors);
    }
    if map.contains_key("cue") {
        if !at_least(SCHEMA_VERSION_CUE) {
            errors.push(format!(
                "a cue block needs schema_version \"{SCHEMA_VERSION_CUE}\""
            ));
        }
        check_cue(log, map.contains_key("subchannel"), &mut errors);
    }
    if map.contains_key("cover") {
        if !at_least(SCHEMA_VERSION_COVER) {
            errors.push(format!(
                "a cover block needs schema_version \"{SCHEMA_VERSION_COVER}\""
            ));
        }
        if !map.contains_key("flac") {
            errors.push(
                "a cover block needs a flac block: the picture is stored in the FLAC file"
                    .to_string(),
            );
        }
        check_cover(log, &mut errors);
    }
    if map.contains_key("subchannel") {
        if !at_least(SCHEMA_VERSION_SUBCHANNEL) {
            errors.push(format!(
                "a subchannel block needs schema_version \"{SCHEMA_VERSION_SUBCHANNEL}\""
            ));
        }
        check_subchannel(log, &mut errors);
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

/// The sub-channel record must name a real scan file and claim nothing a scan could not read.
fn check_subchannel(log: &Value, errors: &mut Vec<String>) {
    let c = &log["subchannel"];
    if !c["file"].as_str().is_some_and(|f| !f.trim().is_empty()) {
        errors.push("$.subchannel.file must name the scan file".to_string());
    }
    let hash_ok = c["sha256"]
        .as_str()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    if !hash_ok {
        errors.push("$.subchannel.sha256 must be 64 hexadecimal digits".to_string());
    }
    match (c["pregap_start_lba"].as_u64(), c["pregap_sectors"].as_u64()) {
        (None, None) if c["pregap_start_lba"].is_null() && c["pregap_sectors"].is_null() => {}
        (Some(_), Some(n)) if n >= 1 => {}
        _ => errors.push(
            "$.subchannel.pregap_start_lba and pregap_sectors go together: both absent, or a start and a length of at least 1"
                .to_string(),
        ),
    }
    if !c["isrc"].is_null() && !c["isrc"].as_str().is_some_and(subchannel::is_valid_isrc) {
        errors.push("$.subchannel.isrc must be a well-formed ISRC or null".to_string());
    }
    if !c["mcn"].is_null() && !c["mcn"].as_str().is_some_and(subchannel::is_valid_mcn) {
        errors.push(
            "$.subchannel.mcn must be a 13-digit number with a valid check digit or null"
                .to_string(),
        );
    }
    if c["evidence"].as_str() != Some("advertised_by_disc_crc_checked") {
        errors.push(
            "$.subchannel.evidence must be advertised_by_disc_crc_checked: a scan reads what the disc says and compares it with nothing"
                .to_string(),
        );
    }
    if !c["note"].as_str().is_some_and(|n| !n.trim().is_empty()) {
        errors.push("$.subchannel.note must say what the values are".to_string());
    }
}

/// The cover record must describe a real, checked picture and claim nothing about its origin.
fn check_cover(log: &Value, errors: &mut Vec<String>) {
    let c = &log["cover"];
    if !c["file"].as_str().is_some_and(|f| !f.trim().is_empty()) {
        errors.push("$.cover.file must name the picture file".to_string());
    }
    let hash_ok = c["sha256"]
        .as_str()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    if !hash_ok {
        errors.push("$.cover.sha256 must be 64 hexadecimal digits".to_string());
    }
    if !matches!(c["media_type"].as_str(), Some("image/jpeg" | "image/png")) {
        errors.push("$.cover.media_type must be image/jpeg or image/png".to_string());
    }
    for key in ["width", "height"] {
        if !c[key].as_u64().is_some_and(|n| n >= 1) {
            errors.push(format!("$.cover.{key} must be at least 1"));
        }
    }
    if !c["bytes"]
        .as_u64()
        .is_some_and(|n| (1..=5 * 1024 * 1024).contains(&n))
    {
        errors.push("$.cover.bytes must be between 1 and 5242880".to_string());
    }
    if c["embedded"].as_bool() != Some(true) {
        errors.push("$.cover.embedded must be true: the block exists only for a picture that was read back from the FLAC file".to_string());
    }
    if c["source"].as_str() != Some("user_supplied_file") {
        errors.push(
            "$.cover.source must be user_supplied_file: the log cannot know where a file came from"
                .to_string(),
        );
    }
    if !c["note"].as_str().is_some_and(|n| !n.trim().is_empty()) {
        errors.push("$.cover.note must say that the picture is decoration".to_string());
    }
}

/// The CUE record must describe a real sheet and must not claim what the tool cannot know.
fn check_cue(log: &Value, has_subchannel: bool, errors: &mut Vec<String>) {
    let c = &log["cue"];
    if !c["file"]
        .as_str()
        .is_some_and(|f| f.to_ascii_lowercase().ends_with(".cue") && f.trim().len() > 4)
    {
        errors.push("$.cue.file must name the .cue file".to_string());
    }
    let hash_ok = c["sha256"]
        .as_str()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
    if !hash_ok {
        errors.push("$.cue.sha256 must be 64 hexadecimal digits".to_string());
    }
    if !c["tracks"].as_u64().is_some_and(|n| n >= 1) {
        errors.push("$.cue.tracks must be at least 1".to_string());
    }
    for key in ["index_00", "isrc", "catalog"] {
        match c[key].as_bool() {
            Some(false) => {}
            Some(true) if has_subchannel => {}
            _ => errors.push(format!(
                "$.cue.{key} must be false unless a subchannel block (a scan of the sub-channel) backs it"
            )),
        }
    }
    if !c["note"].as_str().is_some_and(|n| !n.trim().is_empty()) {
        errors.push("$.cue.note must say what the sheet leaves out".to_string());
    }
}

/// The metadata block must say where the tags and the name came from, and fit this log.
fn check_metadata(log: &Value, errors: &mut Vec<String>) {
    let m = &log["metadata"];
    let source = m["source"].as_str();
    let evidence = m["evidence"].as_str();
    let text_ok = |v: &Value| v.as_str().is_some_and(|s| !s.trim().is_empty());
    match source {
        Some("file") => {
            if !text_ok(&m["file"]) {
                errors.push("$.metadata.file must name the metadata file".to_string());
            }
            let hash_ok = m["file_sha256"]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()));
            if !hash_ok {
                errors.push("$.metadata.file_sha256 must be 64 hexadecimal digits".to_string());
            }
            if evidence != Some("user_supplied") {
                errors.push("$.metadata.evidence must be \"user_supplied\" for a file".to_string());
            }
        }
        Some("cd-text") => {
            if !m["file"].is_null() || !m["file_sha256"].is_null() {
                errors
                    .push("$.metadata.file and file_sha256 must be empty for CD-Text".to_string());
            }
            if evidence != Some("advertised") {
                errors.push("$.metadata.evidence must be \"advertised\" for CD-Text".to_string());
            }
        }
        _ => errors.push("$.metadata.source must be \"file\" or \"cd-text\"".to_string()),
    }
    if !matches!(m["layout"].as_str(), Some("album" | "flat")) {
        errors.push("$.metadata.layout must be \"album\" or \"flat\"".to_string());
    }
    if !text_ok(&m["album"]["title"]) || !text_ok(&m["album"]["artist"]) {
        errors.push("$.metadata.album must have a title and an artist".to_string());
    }
    let (disc, total) = (
        m["album"]["disc"].as_u64(),
        m["album"]["disc_total"].as_u64(),
    );
    if !matches!((disc, total), (Some(d), Some(t)) if d >= 1 && d <= t) {
        errors
            .push("$.metadata.album disc must be at least 1 and not above disc_total".to_string());
    }
    if m["track"]["number"] != log["track"]["number"] {
        errors.push("$.metadata.track.number must be the track this log is about".to_string());
    }
    if !text_ok(&m["track"]["title"]) || !text_ok(&m["track"]["artist"]) {
        errors.push("$.metadata.track must have a title and an artist".to_string());
    }
}

fn normalized(v: &Value) -> Option<String> {
    v.as_str().map(|s| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    })
}

/// An offset describes the output alignment; this module cannot measure it. It may be called
/// validated only when the record of a measurement that validated it for this very drive model
/// and firmware revision travels with the log; a bare `true` is rejected.
fn check_offset(log: &Value, errors: &mut Vec<String>) {
    let offset = &log["offset"];
    if !offset["samples"].is_i64() {
        errors.push("$.offset.samples must be an integer".to_string());
    }
    let has_validation = offset.get("validation").is_some_and(|v| !v.is_null());
    match offset["validated_for_physical_drive"].as_bool() {
        Some(false) => {
            if has_validation {
                errors.push(
                    "$.offset.validation is present but validated_for_physical_drive is not true"
                        .to_string(),
                );
            }
        }
        Some(true) => check_offset_validation(log, errors),
        None => errors.push("$.offset.validated_for_physical_drive must be true or false".into()),
    }
}

/// The claim that an offset is validated needs the record behind it, and the record must be for
/// this offset and this drive.
fn check_offset_validation(log: &Value, errors: &mut Vec<String>) {
    let offset = &log["offset"];
    let validation = &offset["validation"];
    let has_measurements = validation["measurements"]
        .as_array()
        .is_some_and(|m| !m.is_empty());
    if !(validation.is_object() && has_measurements && validation["record"].is_string()) {
        errors.push(
            "$.offset.validated_for_physical_drive is true but $.offset.validation has no record \
             with measurements"
                .to_string(),
        );
        return;
    }
    if validation["correction_samples"] != offset["samples"] {
        errors
            .push("$.offset.validation.correction_samples must equal $.offset.samples".to_string());
    }
    let drive = &log["drive"]["identity"]["value"];
    if drive.is_null() {
        errors.push(
            "$.offset.validated_for_physical_drive is true but the drive identity is unknown, so \
             the record cannot be tied to the drive"
                .to_string(),
        );
        return;
    }
    let same = [
        ("vendor", "vendor"),
        ("product", "product"),
        ("firmware_revision", "revision"),
    ]
    .iter()
    .all(|(record_key, drive_key)| {
        let (a, b) = (
            normalized(&validation[*record_key]),
            normalized(&drive[*drive_key]),
        );
        a.is_some() && a == b
    });
    if !same {
        errors.push(
            "$.offset.validation does not match the drive that was read (vendor, product and \
             firmware revision must be equal)"
                .to_string(),
        );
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

const AR_RESULTS: [&str; 7] = [
    "not_looked_up",
    "not_computed",
    "matched_v1",
    "matched_v2",
    "matched_v1_and_v2",
    "no_match",
    "disc_not_in_database",
];

/// An AccurateRip result must be backed by what it claims: a match needs checksums and
/// confidences, and only a match may change `external_verification`.
fn check_accuraterip(log: &Value, errors: &mut Vec<String>) {
    let ar = &log["accuraterip"];
    let result = ar["result"].as_str();
    let Some(result) = result.filter(|r| AR_RESULTS.contains(r)) else {
        errors.push(format!(
            "$.accuraterip.result must be one of {AR_RESULTS:?}"
        ));
        return;
    };
    let is_hex8 = |v: &Value| {
        v.as_str()
            .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    let computed = result != "not_computed";
    if computed {
        let disc = &ar["disc"];
        if !(is_hex8(&disc["id1"])
            && is_hex8(&disc["id2"])
            && is_hex8(&disc["cddb"])
            && disc["file_name"].is_string()
            && disc["track_count"].is_u64())
        {
            errors.push(
                "$.accuraterip.disc must hold the three IDs, track count and file name".into(),
            );
        }
        if !(is_hex8(&ar["checksum"]["v1"]) && is_hex8(&ar["checksum"]["v2"])) {
            errors
                .push("$.accuraterip.checksum must hold v1 and v2 as 8 hexadecimal digits".into());
        }
    } else if !ar["reason"].is_string() {
        errors.push("$.accuraterip.reason must say why nothing was computed".to_string());
    }

    let looked_up = !matches!(result, "not_looked_up" | "not_computed");
    let source = ar["entry_source"].as_str();
    if looked_up == (source == Some("none") || source.is_none()) {
        errors.push(
            "$.accuraterip.entry_source must be \"none\" exactly when no entry was consulted"
                .into(),
        );
    }

    let confidence = |key: &str| ar[key].as_u64();
    let wants_v1 = matches!(result, "matched_v1" | "matched_v1_and_v2");
    let wants_v2 = matches!(result, "matched_v2" | "matched_v1_and_v2");
    for (key, wanted) in [("v1_confidence", wants_v1), ("v2_confidence", wants_v2)] {
        let ok = if wanted {
            confidence(key).is_some_and(|c| c > 0)
        } else {
            ar[key].is_null()
        };
        if !ok {
            errors.push(format!(
                "$.accuraterip.{key} must be a positive number for a match on that version and empty otherwise"
            ));
        }
    }
}

const CTDB_RESULTS: [&str; 5] = [
    "not_looked_up",
    "not_computed",
    "matched",
    "no_match",
    "disc_not_in_database",
];

/// A CTDB result must be backed by what it claims: a computed result needs the ID, the lookup URL
/// and the CRC, a match needs a confidence, and a response is consulted exactly when the result
/// says so.
fn check_ctdb(log: &Value, errors: &mut Vec<String>) {
    let c = &log["ctdb"];
    let Some(result) = c["result"].as_str().filter(|r| CTDB_RESULTS.contains(r)) else {
        errors.push(format!("$.ctdb.result must be one of {CTDB_RESULTS:?}"));
        return;
    };
    if result != "not_computed" {
        let id_ok = c["toc_id"].as_str().is_some_and(|s| {
            s.len() == 28
                && s.ends_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        });
        if !id_ok {
            errors.push("$.ctdb.toc_id must be a 28-character CTDB ID".into());
        }
        if !c["lookup_url"]
            .as_str()
            .is_some_and(|u| u.starts_with("https://"))
        {
            errors.push("$.ctdb.lookup_url must be an https URL".into());
        }
        if !c["crc32"]
            .as_str()
            .is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            errors.push("$.ctdb.crc32 must be 8 hexadecimal digits".into());
        }
        if !c["crc32_scope"].is_string() {
            errors.push("$.ctdb.crc32_scope must say what the CRC covers".into());
        }
    } else {
        if !c["reason"].is_string() {
            errors.push("$.ctdb.reason must say why nothing was computed".to_string());
        }
        if !c["crc32_scope"].is_null() {
            errors.push("$.ctdb.crc32_scope must be empty when nothing was computed".into());
        }
    }

    let looked_up = !matches!(result, "not_looked_up" | "not_computed");
    let source = c["response_source"].as_str();
    let source_ok = if looked_up {
        matches!(source, Some("file" | "downloaded"))
    } else {
        source == Some("none")
    };
    if !source_ok {
        errors.push(
            "$.ctdb.response_source must be \"none\" exactly when no response was consulted, \
             otherwise \"file\" or \"downloaded\""
                .into(),
        );
    }

    let confidence_ok = if result == "matched" {
        c["confidence"].as_u64().is_some_and(|n| n > 0)
    } else {
        c["confidence"].is_null()
    };
    if !confidence_ok {
        errors.push(
            "$.ctdb.confidence must be a positive number for a match and empty otherwise".into(),
        );
    }
}

/// Database evidence is claimed exactly when a database result is a match, whichever database.
fn check_database_evidence(log: &Value, errors: &mut Vec<String>) {
    let accuraterip_matched = matches!(
        log["accuraterip"]["result"].as_str(),
        Some("matched_v1" | "matched_v2" | "matched_v1_and_v2")
    );
    let ctdb_matched = log["ctdb"]["result"].as_str() == Some("matched");
    let matched = accuraterip_matched || ctdb_matched;
    let evidence = log["external_verification"]["evidence"].as_str();
    let value = &log["external_verification"]["value"];
    if matched != (evidence == Some("database") && value.is_string()) {
        errors.push(
            "$.external_verification must be database evidence with a value exactly when \
             accuraterip.result or ctdb.result is a match"
                .to_string(),
        );
    }
    if !matched && evidence == Some("database") {
        errors.push("$.external_verification may only be database evidence after a match".into());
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
