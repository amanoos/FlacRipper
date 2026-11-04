//! Human-readable rendering of a rip log.

use std::fmt::Write as _;

use crate::log::RipLog;

pub fn render_rip_markdown(log: &RipLog) -> String {
    let mut out = String::new();
    let t = &log.track;
    let r = &log.result;
    let c = &r.counts;

    let _ = writeln!(out, "# Secure rip log\n");
    let _ = writeln!(out, "- **Generated:** {} (UTC)", log.generated_utc);
    let _ = writeln!(
        out,
        "- **Tool:** {} {} ({}, {}{})",
        log.tool.name,
        log.tool.version,
        log.tool.rustc,
        log.tool.target,
        log.tool
            .git_commit
            .as_ref()
            .map(|c| format!(", commit {c}"))
            .unwrap_or_default()
    );
    let _ = writeln!(
        out,
        "- **System:** Windows {} ({}), elevated: {}",
        log.system.windows_version.as_deref().unwrap_or("unknown"),
        log.system.architecture,
        if log.system.elevated { "yes" } else { "no" }
    );
    if let Some(label) = &log.media_label {
        let _ = writeln!(out, "- **Media:** {label}");
    }
    match &log.stop_reason {
        None => {
            let _ = writeln!(out, "- **Run:** completed");
        }
        Some(why) => {
            let _ = writeln!(
                out,
                "- **Run:** {} ({why}); this log and the output file are partial",
                log.run_status
            );
        }
    }

    let _ = writeln!(out, "\n## Result\n");
    let _ = writeln!(out, "**Track {}: {}**\n", t.number, r.status);
    let _ = writeln!(out, "{}\n", r.status_meaning);
    let _ = writeln!(
        out,
        "- Database verification: {} ({})",
        log.external_verification.evidence.as_str(),
        log.external_verification.source
    );

    let _ = writeln!(out, "\n## Sectors\n");
    let _ = writeln!(
        out,
        "Track {}: LBA {}..{} ({} sectors)\n",
        t.number, t.first_lba, t.last_lba, t.sectors
    );
    let _ = writeln!(out, "| Outcome | Sectors |\n|---|---|");
    for (name, n) in [
        ("Verified by the first two reads", c.verified_clean),
        ("Verified after extra reads", c.verified_after_retries),
        ("Inconsistent (reads disagree)", c.inconsistent),
        ("Unconfirmed (read once, then failed)", c.unconfirmed),
        ("Unreadable", c.unreadable),
    ] {
        let _ = writeln!(out, "| {name} | {n} |");
    }
    let _ = writeln!(out, "| **Expected** | {} |", c.expected);

    if !r.issues.is_empty() {
        let _ = writeln!(out, "\n## Sectors that needed attention\n");
        let _ = writeln!(
            out,
            "| LBA | Outcome | Reads | Failed reads | Values seen (digest x count) | Written as |\n|---|---|---|---|---|---|"
        );
        for i in &r.issues {
            let values = i
                .values
                .iter()
                .map(|v| format!("{} x{}", &v.digest[..8], v.count))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} | {} |",
                i.lba,
                i.outcome,
                i.reads,
                i.failed_reads,
                if values.is_empty() {
                    "none".into()
                } else {
                    values
                },
                if i.written_as_silence {
                    "silence"
                } else {
                    "audio"
                }
            );
        }
    }

    if !r.read_problems.is_empty() {
        let _ = writeln!(out, "\n## Read problems\n");
        for p in &r.read_problems {
            let _ = writeln!(out, "- LBA {}: {}", p.lba, p.message);
        }
        if r.read_problem_total as usize > r.read_problems.len() {
            let _ = writeln!(out, "- ... {} in total", r.read_problem_total);
        }
    }

    let s = &log.settings;
    let _ = writeln!(out, "\n## How it was read\n");
    let _ = writeln!(
        out,
        "- A sector is accepted when one value is read at least {} times and more often than any other, up to {} reads per sector.",
        s.min_matches, s.max_reads_per_sector
    );
    let _ = writeln!(
        out,
        "- The drive cache is flushed by reading {} sectors at LBA {} between the passes and before each retry ({} flush read(s), {} failed).",
        s.flush_sectors, s.flush_lba, r.flush_reads, r.flush_failures
    );
    let _ = writeln!(out, "- Chunk size: {} sectors.", s.chunk_sectors);
    let _ = writeln!(
        out,
        "- C2 error pointers were not used, and no database was consulted."
    );

    let _ = writeln!(out, "\n## Offset\n");
    let _ = writeln!(
        out,
        "- Applied: {} samples ({}). Validated for this physical drive: {}.",
        log.offset.samples,
        log.offset.source,
        if log.offset.validated_for_physical_drive {
            "yes"
        } else {
            "no"
        }
    );
    let _ = writeln!(out, "- {}", log.offset.note);
    if let Some(v) = &log.offset.validation {
        let _ = writeln!(
            out,
            "- Validation: {} - {}, firmware revision {}, offset {:+}; record: {}",
            v.vendor.trim(),
            v.product.trim(),
            v.firmware_revision.trim(),
            v.correction_samples,
            v.record
        );
        let _ = writeln!(out, "- Limits: {}", v.limits);
        for m in &v.measurements {
            let _ = writeln!(
                out,
                "- Measurement: {} disc {}, track {}: CRC32 {} at this offset matched an entry with confidence {}; with no offset it {}",
                m.database,
                m.disc_id,
                m.track,
                m.crc32_at_offset,
                m.confidence,
                if m.matched_at_zero { "also matched" } else { "did not match" }
            );
        }
    }
    if let Some(pre) = t.pre_emphasis {
        let _ = writeln!(
            out,
            "- Pre-emphasis flag in the TOC: {} (recorded only; no de-emphasis was applied).",
            if pre { "set" } else { "not set" }
        );
    }

    let _ = writeln!(out, "\n## Output\n");
    let o = &log.output;
    let _ = writeln!(out, "- File: {}", o.file);
    let _ = writeln!(out, "- Size: {} bytes", o.bytes);
    let _ = writeln!(out, "- SHA-256: {}", o.sha256);
    let _ = writeln!(out, "- CRC-32: {}", o.crc32);
    let _ = writeln!(out, "- Scope: {}", o.scope);

    if let Some(f) = &log.flac {
        let _ = writeln!(out, "\n## FLAC file\n");
        let _ = writeln!(out, "- File: {}", f.file);
        let _ = writeln!(out, "- Size: {} bytes", f.bytes);
        let _ = writeln!(out, "- Compression level: {}", f.level);
        let _ = writeln!(out, "- Encoder: {}", f.encoder);
        let _ = writeln!(
            out,
            "- Decoder used for the check: {}",
            f.decoder.as_deref().unwrap_or("none (decoding failed)")
        );
        let _ = writeln!(out, "- Decode-back check: {}", f.decode_back);
        let _ = writeln!(out, "- PCM SHA-256 (source): {}", f.source_sha256);
        if let Some(d) = &f.decoded_sha256 {
            let _ = writeln!(out, "- PCM SHA-256 (decoded from the FLAC): {d}");
        }
        if let Some(e) = &f.error {
            let _ = writeln!(out, "- Error: {e}");
        }
        let _ = writeln!(
            out,
            "- The PCM file was {}.",
            if f.pcm_kept {
                "kept"
            } else {
                "deleted after the check passed"
            }
        );
        let _ = writeln!(out, "- {}", f.meaning);
    }

    if let Some(a) = &log.accuraterip {
        let _ = writeln!(out, "\n## AccurateRip\n");
        let _ = writeln!(out, "- Result: {}", a.result);
        if let Some(c) = a.v1_confidence {
            let _ = writeln!(out, "- v1 checksum matches an entry with confidence {c}");
        }
        if let Some(c) = a.v2_confidence {
            let _ = writeln!(out, "- v2 checksum matches an entry with confidence {c}");
        }
        if let Some(why) = &a.reason {
            let _ = writeln!(out, "- Not computed: {why}");
        }
        if let Some(d) = &a.disc {
            let _ = writeln!(
                out,
                "- Disc IDs: {:03}-{}-{}-{} (file {})",
                d.track_count, d.id1, d.id2, d.cddb, d.file_name
            );
        }
        if let Some(c) = &a.checksum {
            let _ = writeln!(out, "- This track: v1 {}, v2 {}", c.v1, c.v2);
        }
        let _ = writeln!(out, "- Offset applied: {} samples", a.offset_samples);
        let _ = writeln!(out, "- Database entry: {}", a.entry_source);
        let _ = writeln!(out, "- {}", a.meaning);
    }

    if let Some(m) = &log.metadata {
        let _ = writeln!(out, "\n## Metadata\n");
        match (m.source.as_str(), &m.file, &m.file_sha256) {
            ("file", Some(file), Some(sha)) => {
                let _ = writeln!(
                    out,
                    "- Source: the metadata file {file} (SHA-256 {sha}); written by the user ({})",
                    m.evidence
                );
            }
            _ => {
                let _ = writeln!(
                    out,
                    "- Source: the disc's CD-Text ({}: the disc says so, nobody checked)",
                    m.evidence
                );
            }
        }
        let _ = writeln!(out, "- Layout: {}", m.layout);
        let a = &m.album;
        let _ = writeln!(out, "- Album: {} - {}", a.artist, a.title);
        if let Some(date) = &a.date {
            let _ = writeln!(out, "- Date: {date}");
        }
        if let Some(genre) = &a.genre {
            let _ = writeln!(out, "- Genre: {genre}");
        }
        let _ = writeln!(out, "- Disc {} of {}", a.disc, a.disc_total);
        let _ = writeln!(out, "- Title: {}", m.track.title);
        let _ = writeln!(out, "- Artist: {}", m.track.artist);
    }

    if let Some(c) = &log.subchannel {
        let _ = writeln!(out, "\n## Sub-channel scan\n");
        let _ = writeln!(out, "- Scan file: {}", c.file);
        let _ = writeln!(out, "- SHA-256: {}", c.sha256);
        match (c.pregap_start_lba, c.pregap_sectors) {
            (Some(lba), Some(n)) => {
                let _ = writeln!(
                    out,
                    "- Pre-gap before this track: from sector {lba}, {n} sectors"
                );
            }
            _ => {
                let _ = writeln!(out, "- Pre-gap before this track: none found");
            }
        }
        if let Some(isrc) = &c.isrc {
            let _ = writeln!(out, "- ISRC: {isrc}");
        }
        if let Some(mcn) = &c.mcn {
            let _ = writeln!(out, "- Catalogue number: {mcn}");
        }
        let _ = writeln!(out, "- {}", c.note);
    }

    if let Some(c) = &log.cover {
        let _ = writeln!(
            out,
            "
## Cover picture
"
        );
        let _ = writeln!(out, "- File: {}", c.file);
        let _ = writeln!(out, "- SHA-256: {}", c.sha256);
        let _ = writeln!(
            out,
            "- {} {}x{}, {} bytes, stored in the FLAC file as the front cover",
            c.media_type, c.width, c.height, c.bytes
        );
        let _ = writeln!(out, "- {}", c.note);
    }

    if let Some(c) = &log.cue {
        let _ = writeln!(out, "\n## CUE sheet\n");
        let _ = writeln!(out, "- File: {}", c.file);
        let _ = writeln!(out, "- SHA-256: {}", c.sha256);
        let _ = writeln!(out, "- Audio tracks listed: {}", c.tracks);
        let _ = writeln!(out, "- {}", c.note);
    }

    if let Some(c) = &log.ctdb {
        let _ = writeln!(out, "\n## CTDB\n");
        let _ = writeln!(out, "- Result: {}", c.result);
        if let Some(n) = c.confidence {
            let _ = writeln!(out, "- CRC32 matches an entry with confidence {n}");
        }
        if let Some(why) = &c.reason {
            let _ = writeln!(out, "- Not computed: {why}");
        }
        if let Some(id) = &c.toc_id {
            let _ = writeln!(out, "- CTDB ID: {id}");
        }
        if let Some(url) = &c.lookup_url {
            let _ = writeln!(out, "- Lookup URL: {url}");
        }
        if let Some(crc) = &c.crc32 {
            let _ = writeln!(out, "- This track: CRC32 {crc}");
        }
        if let Some(scope) = &c.crc32_scope {
            let _ = writeln!(out, "- CRC32 covers: {scope}");
        }
        let _ = writeln!(out, "- Offset applied: {} samples", c.offset_samples);
        let _ = writeln!(out, "- Database response: {}", c.response_source);
        let _ = writeln!(out, "- {}", c.meaning);
    }

    let d = &log.drive;
    let _ = writeln!(out, "\n## Drive\n");
    match &d.identity.value {
        Some(id) => {
            let _ = writeln!(
                out,
                "- {} {}, firmware revision {} (SCSI INQUIRY, {})",
                id.vendor.trim(),
                id.product.trim(),
                id.revision.trim(),
                d.identity.evidence.as_str()
            );
        }
        None => {
            let _ = writeln!(out, "- Identity unknown: {}", d.identity.source);
        }
    }
    if let Some(w) = &d.windows_driver.value {
        let _ = writeln!(
            out,
            "- Windows driver {} (reported by Windows, separate from the firmware revision)",
            w.version.as_deref().unwrap_or("unknown")
        );
    }

    if !log.notes.is_empty() {
        let _ = writeln!(out, "\n## Notes\n");
        for n in &log.notes {
            let _ = writeln!(out, "- {n}");
        }
    }
    out
}
