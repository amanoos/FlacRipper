/// The Vorbis comments written to every FLAC file: only facts the tool knows.
///
/// Nothing here says the track is "verified" or "accurate": the comment states how the audio was
/// read and that no database check was made.
pub fn standard_tags(
    track: u8,
    tool: &str,
    rip_status: &str,
    offset: Option<i32>,
) -> Vec<(String, String)> {
    let offset = match offset {
        None | Some(0) => "no sample offset applied (drive's native alignment)".to_string(),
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
