//! The comments of an exported file: the source's own, minus what would no longer be true of the
//! new audio, plus where it came from and what was done to it.

use crate::album::field_of;

/// What the added comments say about one track.
pub(crate) struct Provenance<'a> {
    pub tool: &'a str,
    pub processed: bool,
    pub profile_name: &'a str,
    pub profile_id: &'a str,
    pub config_hash: &'a str,
    pub source_sha256: &'a str,
    pub output_bits: u32,
    pub date: &'a str,
    pub render_id: &'a str,
}

/// Comments are kept as they are, in order, repeated and unknown ones too, and so is a malformed
/// one without `=`. Not kept: `ENCODER` (another program's file), `REPLAYGAIN_*` (measured on the
/// old audio) and `COMMENT`, which states how the *rip* went and moves to `DSP_SOURCE_COMMENT`.
pub(crate) fn exported_comments(source: &[String], p: &Provenance) -> Vec<String> {
    let mut kept = Vec::new();
    let mut moved = Vec::new();
    for comment in source {
        match field_of(comment).as_deref() {
            Some("COMMENT") => {
                let value = comment.split_once('=').map_or("", |(_, v)| v);
                moved.push(format!("DSP_SOURCE_COMMENT={value}"));
            }
            Some("ENCODER") => {}
            Some(f) if f.starts_with("REPLAYGAIN_") => {}
            _ => kept.push(comment.clone()),
        }
    }
    let what = if p.processed {
        format!(
            "Processed copy made with the sound profile {}",
            p.profile_name
        )
    } else {
        format!(
            "Copy with unchanged audio, made with the sound profile {}",
            p.profile_name
        )
    };
    let rip = if moved.is_empty() {
        ""
    } else {
        "; what the ripper said about the original is in DSP_SOURCE_COMMENT"
    };
    kept.push(format!("COMMENT={what}; this is not the original rip{rip}"));
    kept.push(format!("ENCODER={}", p.tool));
    kept.push(format!("DSP_PROCESSED={}", u8::from(p.processed)));
    for (field, value) in [
        ("PROFILE", p.profile_name),
        ("PROFILE_ID", p.profile_id),
        ("ENGINE_VERSION", crate::ENGINE_VERSION),
        ("CONFIG_HASH", p.config_hash),
        ("SOURCE_SHA256", p.source_sha256),
        ("SOURCE_FORMAT", "16-bit 44100 Hz stereo"),
    ] {
        kept.push(format!("DSP_{field}={value}"));
    }
    kept.push(format!(
        "DSP_OUTPUT_FORMAT={}-bit 44100 Hz stereo",
        p.output_bits
    ));
    kept.push(format!("DSP_EXPORT_DATE={}", p.date));
    kept.push(format!("DSP_RENDER_ID={}", p.render_id));
    kept.extend(moved);
    kept
}
