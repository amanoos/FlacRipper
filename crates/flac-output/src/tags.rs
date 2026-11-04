/// The tags about the rip itself: `ENCODER` and a `COMMENT` that says how the audio was read, what
/// the databases said and which offset was applied. Only facts the tool knows.
///
/// Nothing here says the track is "verified" or "accurate". `database` is the rip log's own
/// phrase for what the databases said (`RipLog::database_summary`), so the comment can never
/// disagree with the log.
///
/// `offset_validated` is true only when the offset equals one that a recorded measurement has
/// validated for the drive that made the rip (the rip log carries the record).
pub fn rip_tags(
    tool: &str,
    rip_status: &str,
    offset: Option<i32>,
    offset_validated: bool,
    database: &str,
) -> Vec<(String, String)> {
    let offset = match offset {
        None | Some(0) => "no sample offset applied (drive's native alignment)".to_string(),
        Some(n) if offset_validated => format!(
            "sample offset {n} applied by user request; validated for this drive by a recorded \
             measurement (docs/offset-validation.md)"
        ),
        Some(n) => format!("sample offset {n} applied by user request, not validated"),
    };
    vec![
        ("ENCODER".into(), tool.to_string()),
        (
            "COMMENT".into(),
            format!("Secure read, rip status {rip_status}; {database}; {offset}"),
        ),
    ]
}

/// The tags a FLAC file gets when there is no album metadata: `TRACKNUMBER` and [`rip_tags`].
pub fn standard_tags(
    track: u8,
    tool: &str,
    rip_status: &str,
    offset: Option<i32>,
    offset_validated: bool,
    database: &str,
) -> Vec<(String, String)> {
    let mut tags = vec![("TRACKNUMBER".to_string(), track.to_string())];
    tags.extend(rip_tags(
        tool,
        rip_status,
        offset,
        offset_validated,
        database,
    ));
    tags
}
