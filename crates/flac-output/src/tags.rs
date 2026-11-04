/// The Vorbis comments written to every FLAC file: only facts the tool knows.
///
/// Nothing here says the track is "verified" or "accurate": the comment states how the audio was
/// read and that no database check was made.
///
/// `offset_validated` is true only when the offset equals one that a recorded measurement has
/// validated for the drive that made the rip (the rip log carries the record).
pub fn standard_tags(
    track: u8,
    tool: &str,
    rip_status: &str,
    offset: Option<i32>,
    offset_validated: bool,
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
        ("TRACKNUMBER".into(), track.to_string()),
        ("ENCODER".into(), tool.to_string()),
        (
            "COMMENT".into(),
            format!("Secure read, rip status {rip_status}; no database check made; {offset}"),
        ),
    ]
}
