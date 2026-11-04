//! The human-readable report. Every fact shows its evidence state and source; unknown facts
//! show the reason; nothing is described as measured unless a test measured it.

use drive_discovery::{
    format_length, lba_to_msf, CommandOutcome, CommandRecord, Evidence, Evidenced, MediaState,
};

use crate::report::Report;

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}

/// Escape a value for use inside a table cell.
fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn row(out: &mut String, item: &str, value: &str, evidence: Evidence, source: &str) {
    out.push_str(&format!(
        "| {} | {} | {} | {} |\n",
        cell(item),
        cell(value),
        evidence.as_str(),
        cell(source)
    ));
}

fn unknown_line<T>(fact: &Evidenced<T>) -> String {
    format!("unknown ({})", fact.source)
}

fn media_phrase(media: &MediaState) -> String {
    match media {
        MediaState::Present { capacity: Some(c) } => format!(
            "present (last LBA {}, block {} bytes)",
            c.last_lba, c.block_len
        ),
        MediaState::Present { capacity: None } => "present (capacity not reported)".to_string(),
        MediaState::NoMedia => "no media (medium not present)".to_string(),
        MediaState::NotReady {
            key_name,
            asc,
            ascq,
        } => format!("not ready ({key_name}, ASC/ASCQ {asc:02X}/{ascq:02X})"),
        MediaState::Unknown { reason } => format!("unknown ({reason})"),
    }
}

fn outcome_phrase(record: &CommandRecord) -> String {
    match &record.outcome {
        CommandOutcome::Ok { bytes } => format!("ok ({bytes} bytes)"),
        CommandOutcome::CheckCondition {
            key_name,
            asc,
            ascq,
            ..
        } => format!("failed: {key_name}, ASC/ASCQ {asc:02X}/{ascq:02X}"),
        CommandOutcome::TransportError { message } => format!("failed: {message}"),
    }
}

pub fn render_markdown(report: &Report) -> String {
    let mut out = String::new();
    header(&mut out, report);
    summary(&mut out, report);
    identity(&mut out, report);
    windows_and_connection(&mut out, report);
    features(&mut out, report);
    cd_capabilities(&mut out, report);
    media_and_disc(&mut out, report);
    read_offset(&mut out, report);
    c2_section(&mut out, report);
    stream_section(&mut out, report);
    overlap_section(&mut out, report);
    pregap_section(&mut out, report);
    lead_out_section(&mut out, report);
    repeat_read(&mut out, report);
    audio_cache(&mut out, report);
    commands(&mut out, report);
    not_tested(&mut out, report);
    redactions(&mut out, report);
    out
}

fn header(out: &mut String, r: &Report) {
    out.push_str("# Optical drive capability report\n\n");
    out.push_str(&format!("- **Generated:** {} (UTC)\n", r.generated_utc));
    let commit = r
        .tool
        .git_commit
        .as_ref()
        .map(|c| format!(", commit {c}"))
        .unwrap_or_default();
    out.push_str(&format!(
        "- **Tool:** {} {} ({}, {}{commit})\n",
        r.tool.name, r.tool.version, r.tool.rustc, r.tool.target
    ));
    out.push_str(&format!(
        "- **System:** Windows {} ({}), elevated: {}\n",
        r.system.windows_version.as_deref().unwrap_or("unknown"),
        r.system.architecture,
        yes_no(r.system.elevated)
    ));
    out.push_str(&format!(
        "- **Media:** {}\n",
        r.media_label.as_deref().unwrap_or("not labelled")
    ));
    if r.run_status == "cancelled" {
        out.push_str("- **Run:** cancelled before it finished; this report is partial\n\n");
    } else {
        out.push_str("- **Run:** completed\n\n");
    }
}

fn summary(out: &mut String, r: &Report) {
    out.push_str("## Summary\n\n");
    match &r.drive.identity.value {
        Some(i) => out.push_str(&format!(
            "- Drive: **{} {}**, firmware revision (SCSI INQUIRY) **{}**.\n",
            i.vendor, i.product, i.revision
        )),
        None => out.push_str(&format!("- Drive: {}.\n", unknown_line(&r.drive.identity))),
    }
    match &r.drive.windows_driver.value {
        Some(d) => out.push_str(&format!(
            "- Windows driver {} ({}, {}), reported by Windows and separate from the firmware revision.\n",
            d.version.as_deref().unwrap_or("unknown"),
            d.provider.as_deref().unwrap_or("unknown provider"),
            d.date.as_deref().unwrap_or("unknown date"),
        )),
        None => out.push_str(&format!(
            "- Windows driver: {}.\n",
            unknown_line(&r.drive.windows_driver)
        )),
    }
    match &r.drive.transport.value {
        Some(t) => out.push_str(&format!("- Connection: {t} (system-reported).\n")),
        None => out.push_str(&format!(
            "- Connection: {}.\n",
            unknown_line(&r.drive.transport)
        )),
    }
    out.push_str(&format!(
        "- Media: {}.\n",
        media_phrase(&r.capabilities.media.value)
    ));
    match &r.disc.toc.value {
        Some(toc) => {
            let audio = toc.audio_tracks().count();
            let data = toc.tracks.len() - audio;
            let kind = if toc.is_mixed_mode() {
                format!("mixed-mode, {audio} audio and {data} data track(s)")
            } else if data > 0 {
                format!("{data} data track(s)")
            } else {
                format!("{audio} audio track(s)")
            };
            out.push_str(&format!("- Disc: {kind}.\n"));
        }
        None => out.push_str(&format!("- Disc: {}.\n", unknown_line(&r.disc.toc))),
    }
    let sent = r.capabilities.command_log.len() + r.disc.command_log.len();
    out.push_str(&format!(
        "- Commands: {sent} sent, {} failed.\n",
        r.command_failures.len()
    ));
    let facts = [
        ("drive identity", r.drive.identity.value.is_some()),
        ("Windows driver", r.drive.windows_driver.value.is_some()),
        (
            "advertised features",
            r.capabilities.configuration.value.is_some(),
        ),
        (
            "CD capabilities",
            r.capabilities.cd_capabilities.value.is_some(),
        ),
        (
            "media state",
            !matches!(r.capabilities.media.value, MediaState::Unknown { .. }),
        ),
        ("table of contents", r.disc.toc.value.is_some()),
    ];
    let names = |wanted: bool| -> Vec<&str> {
        facts
            .iter()
            .filter(|(_, read)| *read == wanted)
            .map(|(name, _)| *name)
            .collect()
    };
    let (read, unread) = (names(true), names(false));
    if !read.is_empty() {
        out.push_str(&format!(
            "- Read from the drive or Windows: {}.\n",
            read.join(", ")
        ));
    }
    if !unread.is_empty() {
        out.push_str(&format!("- Could not be read: {}.\n", unread.join(", ")));
    }
    let f = &r.findings;
    let attempted: Vec<&str> = [
        (
            "repeat-read consistency",
            f.repeat_read_consistency.is_some(),
        ),
        ("audio cache", f.audio_cache.is_some()),
        ("boundary overlap", f.boundary_overlap.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, ran)| ran.then_some(name))
    .collect();
    if r.not_tested.is_empty() {
        out.push_str(
            "- Assessment: every planned behaviour test ran; see the evidence column.\n\n",
        );
    } else if attempted.is_empty() {
        out.push_str(concat!(
            "- Assessment: no behaviour test has run, so every capability below is as advertised, ",
            "not measured.\n\n"
        ));
    } else {
        out.push_str(&format!(
            "- Assessment: behaviour tests attempted: {}. Everything else below is as advertised or \
             from a database, not measured on this drive.\n\n",
            attempted.join(", ")
        ));
    }
}

fn table_header(out: &mut String) {
    out.push_str("| Item | Value | Evidence | Source |\n|---|---|---|---|\n");
}

fn identity(out: &mut String, r: &Report) {
    out.push_str("## Drive identity\n\n");
    table_header(out);
    let id = &r.drive.identity;
    match &id.value {
        Some(i) => {
            row(out, "Vendor", &i.vendor, id.evidence, &id.source);
            row(out, "Product", &i.product, id.evidence, &id.source);
            row(
                out,
                "Firmware revision (SCSI INQUIRY)",
                &i.revision,
                id.evidence,
                &id.source,
            );
            let kind = if i.is_optical() {
                "CD/DVD"
            } else {
                "not an optical device"
            };
            row(
                out,
                "Device type",
                &format!("{kind} ({:#04x})", i.peripheral_device_type),
                id.evidence,
                &id.source,
            );
        }
        None => row(out, "Identity", "unknown", id.evidence, &id.source),
    }
    out.push('\n');
}

fn windows_and_connection(out: &mut String, r: &Report) {
    out.push_str("## Windows driver and connection\n\n");
    table_header(out);
    let d = &r.drive.windows_driver;
    match &d.value {
        Some(v) => {
            let field = |x: &Option<String>| x.clone().unwrap_or_else(|| "unknown".to_string());
            row(out, "Device name", &field(&v.name), d.evidence, &d.source);
            row(
                out,
                "Driver version",
                &field(&v.version),
                d.evidence,
                &d.source,
            );
            row(
                out,
                "Driver provider",
                &field(&v.provider),
                d.evidence,
                &d.source,
            );
            row(out, "Driver date", &field(&v.date), d.evidence, &d.source);
        }
        None => row(out, "Windows driver", "unknown", d.evidence, &d.source),
    }
    let t = &r.drive.transport;
    row(
        out,
        "Transport",
        t.value.as_deref().unwrap_or("unknown"),
        t.evidence,
        &t.source,
    );
    if let Some(path) = &r.drive.instance_path {
        row(
            out,
            "Instance path",
            path,
            Evidence::Advertised,
            "Windows device properties (SetupAPI)",
        );
    }
    out.push('\n');
}

fn features(out: &mut String, r: &Report) {
    out.push_str("## Advertised features\n\n");
    let c = &r.capabilities.configuration;
    match &c.value {
        Some(cfg) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                c.evidence.as_str(),
                c.source
            ));
            out.push_str(&format!(
                "- Current profile: {} ({:#06x})\n",
                cfg.current_profile_name(),
                cfg.current_profile
            ));
            let profiles: Vec<String> = cfg
                .profiles
                .iter()
                .map(|p| format!("{}{}", p.name(), if p.current { "*" } else { "" }))
                .collect();
            out.push_str(&format!("- Profiles: {}\n", profiles.join(", ")));
            let names: Vec<String> = cfg.features.iter().map(|f| f.name()).collect();
            out.push_str(&format!("- Feature list: {}\n", names.join(", ")));
            match cfg.cd_read() {
                Some(cd) => out.push_str(&format!(
                    "- CD Read feature: C2 flags: {}, CD-Text: {}, digital audio play: {}\n",
                    yes_no(cd.c2_flags),
                    yes_no(cd.cd_text),
                    yes_no(cd.digital_audio_play)
                )),
                None => out.push_str("- CD Read feature: not listed by the drive\n"),
            }
            if !cfg.complete {
                out.push_str("- The response was cut short; the feature list may be incomplete.\n");
            }
        }
        None => out.push_str(&format!("{}\n", unknown_line(c))),
    }
    out.push('\n');
}

fn cd_capabilities(out: &mut String, r: &Report) {
    out.push_str("## CD capabilities (MODE SENSE page 0x2A)\n\n");
    let c = &r.capabilities.cd_capabilities;
    match &c.value {
        Some(caps) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                c.evidence.as_str(),
                c.source
            ));
            out.push_str(&format!(
                "- CD-DA commands: {}\n- CD-DA stream accurate: {}\n- C2 pointers: {}\n- Audio play: {}\n- Multi-session: {}\n",
                yes_no(caps.cdda_commands_supported),
                yes_no(caps.cdda_stream_accurate),
                yes_no(caps.c2_pointers_supported),
                yes_no(caps.audio_play),
                yes_no(caps.multi_session)
            ));
        }
        None => out.push_str(&format!("{}\n", unknown_line(c))),
    }
    out.push('\n');
}

fn media_and_disc(out: &mut String, r: &Report) {
    let media = &r.capabilities.media;
    out.push_str("## Media\n\n");
    out.push_str(&format!(
        "- State: {} (evidence: {}, source: {})\n\n",
        media_phrase(&media.value),
        media.evidence.as_str(),
        media.source
    ));

    out.push_str("## Table of contents\n\n");
    let toc = &r.disc.toc;
    match &toc.value {
        Some(t) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                toc.evidence.as_str(),
                toc.source
            ));
            out.push_str(
                "| Track | Type | Start LBA | Start MSF | Length |\n|---|---|---|---|---|\n",
            );
            for tr in &t.tracks {
                let (m, s, f) = lba_to_msf(tr.lba_start);
                let length = tr
                    .length_sectors
                    .map_or_else(|| "unknown".to_string(), format_length);
                out.push_str(&format!(
                    "| {:02} | {} | {} | {m:02}:{s:02}:{f:02} | {length} |\n",
                    tr.number,
                    if tr.is_audio { "audio" } else { "data" },
                    tr.lba_start
                ));
            }
            match t.leadout_lba {
                Some(l) => out.push_str(&format!("\nLead-out: LBA {l}\n")),
                None => out.push_str("\nLead-out: not reported\n"),
            }
            let emphasised: Vec<String> = t
                .tracks
                .iter()
                .filter(|x| x.pre_emphasis)
                .map(|x| x.number.to_string())
                .collect();
            if !emphasised.is_empty() {
                out.push_str(&format!(
                    "Pre-emphasis flagged on track(s): {}\n",
                    emphasised.join(", ")
                ));
            }
        }
        None => out.push_str(&format!("{}\n", unknown_line(toc))),
    }
    out.push('\n');

    out.push_str("## CD-Text\n\n");
    let text = &r.disc.cd_text;
    match &text.value {
        Some(t) => {
            if let Some(a) = &t.album_title {
                out.push_str(&format!("- Album: {a}\n"));
            }
            if let Some(a) = &t.album_artist {
                out.push_str(&format!("- Artist: {a}\n"));
            }
            for tr in &t.tracks {
                out.push_str(&format!(
                    "- {:02}: {}\n",
                    tr.number,
                    tr.title.as_deref().unwrap_or("(untitled)")
                ));
            }
        }
        None if text.evidence == Evidence::Unknown => {
            out.push_str(&format!("{}\n", unknown_line(text)))
        }
        None => out.push_str(&format!("None ({}).\n", text.source)),
    }
    out.push('\n');
}

fn commands(out: &mut String, r: &Report) {
    out.push_str("## Commands\n\n| Command | Result | Time (ms) |\n|---|---|---|\n");
    for rec in r
        .capabilities
        .command_log
        .iter()
        .chain(r.disc.command_log.iter())
    {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            cell(&rec.command),
            cell(&outcome_phrase(rec)),
            rec.duration_ms
        ));
    }
    out.push('\n');

    if !r.command_failures.is_empty() {
        out.push_str("## Commands that failed\n\n");
        for rec in &r.command_failures {
            out.push_str(&format!("- {}: {}\n", rec.command, outcome_phrase(rec)));
        }
        out.push('\n');
    }
}

fn not_tested(out: &mut String, r: &Report) {
    out.push_str("## Not tested\n\n");
    if r.not_tested.is_empty() {
        out.push_str("Nothing was left untested.\n\n");
        return;
    }
    for n in &r.not_tested {
        out.push_str(&format!("- `{}`: {}\n", n.id, n.reason));
    }
    out.push('\n');
}

fn redactions(out: &mut String, r: &Report) {
    out.push_str("## Redactions\n\n");
    if r.redactions.is_empty() {
        out.push_str("None.\n");
    } else {
        for x in &r.redactions {
            out.push_str(&format!("- {x}\n"));
        }
    }
}

fn lba_range_text(r: &[u32; 2]) -> String {
    if r[0] == r[1] {
        format!("LBA {}", r[0])
    } else {
        format!("LBA {}-{}", r[0], r[1])
    }
}

fn repeat_read(out: &mut String, r: &Report) {
    let Some(fact) = &r.findings.repeat_read_consistency else {
        return;
    };
    out.push_str("## Repeat-read consistency\n\n");
    match &fact.value {
        Some(res) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n",
                fact.evidence.as_str(),
                fact.source
            ));
            out.push_str(&format!(
                "Media: {}\n\n",
                res.media_label.as_deref().unwrap_or("not labelled")
            ));
            if res.identical {
                out.push_str(&format!(
                    "- Result: identical across {} passes ({} sectors from LBA {})\n",
                    res.passes, res.sectors, res.first_lba
                ));
            } else {
                let ranges: Vec<String> = res.mismatch_ranges.iter().map(lba_range_text).collect();
                let more = if res.lists_truncated {
                    " (list truncated)"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "- Result: {} sector(s) differ from the first pass: {}{more}\n",
                    res.mismatched_sector_count,
                    ranges.join(", ")
                ));
            }
            for (i, hash) in res.pass_sha256.iter().enumerate() {
                out.push_str(&format!("- Pass {} SHA-256: {hash}\n", i + 1));
            }
            out.push_str(&format!("- Note: {}\n", res.caveat));
        }
        None => out.push_str(&format!("{}\n", unknown_line(fact))),
    }
    out.push('\n');
}

fn read_offset(out: &mut String, r: &Report) {
    let Some(fact) = &r.findings.read_offset_lookup else {
        return;
    };
    out.push_str("## Read offset (database lookup)\n\n");
    match &fact.value {
        Some(f) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                fact.evidence.as_str(),
                fact.source
            ));
            out.push_str(&format!("- Drive entry: {}\n", f.drive_entry));
            out.push_str(&format!(
                "- Correction offset: {:+} samples ({} submission(s), {}% agree)\n",
                f.correction_samples, f.submissions, f.agreement_percent
            ));
            out.push_str(&format!(
                "- Validated for this physical drive: {}\n",
                yes_no(f.validated_for_physical_drive)
            ));
            out.push_str(&format!("- Note: {}\n", f.note));
            if let Some(v) = &f.validation {
                out.push_str(&format!(
                    "- Validation accepted by the {} on {} for firmware revision {}; record: {}\n",
                    v.decided_by, v.decided_on, v.firmware_revision, v.record
                ));
                out.push_str(&format!("- Limits: {}\n", v.limits));
                for e in &v.measurements {
                    out.push_str(&format!(
                        "- Evidence: {} disc {}, track {}: CRC32 {} at this offset matched an \
                         entry with confidence {}; with no offset it {}\n",
                        e.database,
                        e.disc_id,
                        e.track,
                        e.crc32_at_offset,
                        e.confidence,
                        if e.matched_at_zero {
                            "also matched"
                        } else {
                            "did not match"
                        }
                    ));
                }
            }
        }
        None => out.push_str(&format!("{}\n", unknown_line(fact))),
    }
    out.push('\n');
}

fn cache_verdict_text(r: &crate::cache::CacheTestResult) -> String {
    use crate::cache::CacheVerdict;
    match r.verdict {
        CacheVerdict::CacheDetected => format!(
            "cache detected (confidence: {}, {} of {} trials, median speed-up {}x)",
            r.confidence,
            r.cached_trials,
            r.trials.len(),
            r.median_speedup
                .map_or("unknown".to_string(), |s| format!("{s:.1}"))
        ),
        CacheVerdict::NoEffectObserved => format!(
            "no speed-up observed in {} trials (this does not prove the drive has no cache)",
            r.trials.len()
        ),
        CacheVerdict::Inconclusive => format!(
            "inconclusive ({} of {} trials showed a speed-up)",
            r.cached_trials,
            r.trials.len()
        ),
    }
}

fn audio_cache(out: &mut String, r: &Report) {
    let Some(fact) = &r.findings.audio_cache else {
        return;
    };
    out.push_str("## Audio cache\n\n");
    match &fact.value {
        Some(res) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n",
                fact.evidence.as_str(),
                fact.source
            ));
            out.push_str(&format!(
                "Media: {}\n\n",
                res.media_label.as_deref().unwrap_or("not labelled")
            ));
            out.push_str(&format!("- Verdict: {}\n", cache_verdict_text(res)));
            out.push_str(&format!(
                "- Regions: target LBA {} ({} sectors), flush LBA {} ({} sectors)\n\n",
                res.target_lba, res.target_sectors, res.flush_lba, res.flush_sectors
            ));
            out.push_str(
                "| Trial | Re-read after flush (ms) | Immediate re-read (ms) | Speed-up | Counted as cached | Same audio |\n\
                 |---|---|---|---|---|---|\n",
            );
            for (i, t) in res.trials.iter().enumerate() {
                out.push_str(&format!(
                    "| {} | {:.1} | {:.1} | {:.1}x | {} | {} |\n",
                    i + 1,
                    t.cold_ms,
                    t.rewarm_ms,
                    t.speedup,
                    yes_no(t.counted_as_cached),
                    yes_no(t.data_matched)
                ));
            }
            for note in &res.notes {
                out.push_str(&format!("\n- Note: {note}\n"));
            }
        }
        None => out.push_str(&format!("{}\n", unknown_line(fact))),
    }
    out.push('\n');
}

fn optional_yes_no(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "yes",
        Some(false) => "no",
        None => "unknown",
    }
}

fn c2_section(out: &mut String, r: &Report) {
    let fact = &r.findings.c2_reliability;
    out.push_str("## C2 error pointers\n\n");
    match &fact.value {
        Some(a) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                fact.evidence.as_str(),
                fact.source
            ));
            out.push_str(&format!(
                "- Advertised by the CD Read feature: {}\n- Advertised by mode page 0x2A: {}\n- Advertisements agree: {}\n",
                optional_yes_no(a.advertised_cd_read_feature),
                optional_yes_no(a.advertised_mode_page),
                optional_yes_no(a.advertised_consistent)
            ));
            match &a.probe {
                Some(p) => {
                    let detail = match p.outcome.as_str() {
                        "delivered" => format!(
                            "{} sectors returned with C2 data, {} error bit(s) set",
                            p.sectors.unwrap_or(0),
                            p.c2_error_bits_set.unwrap_or(0)
                        ),
                        _ => p.detail.clone().unwrap_or_default(),
                    };
                    out.push_str(&format!("- Probe read: {} ({detail})\n", p.outcome));
                }
                None => out.push_str("- Probe read: not run\n"),
            }
            out.push_str(&format!("- Reliability: {}\n", a.reliability));
            for note in &a.notes {
                out.push_str(&format!("- Note: {note}\n"));
            }
            out.push_str(&format!("- Recommendation: {}\n", a.recommendation));
        }
        None => out.push_str(&format!("{}\n", unknown_line(fact))),
    }
    out.push('\n');
}

fn stream_section(out: &mut String, r: &Report) {
    let fact = &r.findings.accurate_stream;
    out.push_str("## Accurate Stream\n\n");
    match &fact.value {
        Some(a) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                fact.evidence.as_str(),
                fact.source
            ));
            out.push_str(&format!(
                "- Advertised by the drive: {} ({})\n- Tested: {}\n- Conclusion: {}\n- Reason: {}\n",
                optional_yes_no(a.advertised),
                a.advertised_source,
                yes_no(a.tested),
                a.conclusion,
                a.reason
            ));
        }
        None => out.push_str(&format!("{}\n", unknown_line(fact))),
    }
    out.push('\n');
}

/// `unknown (reason)` for a fact that could not be determined, or `not run (...)` for a test that
/// did not run.
fn not_run_or_unknown<T>(fact: &Evidenced<T>) -> String {
    if fact.evidence == Evidence::NotTested {
        format!("not run ({})", fact.source)
    } else {
        unknown_line(fact)
    }
}

fn edge_read_line(read: &crate::edges::EdgeReadRecord) -> String {
    let detail = match read.outcome.as_str() {
        "delivered" => format!(
            "{} sectors, {}",
            read.sectors,
            if read.all_zero == Some(true) {
                "silence"
            } else {
                "audio"
            }
        ),
        _ => read.detail.clone().unwrap_or_default(),
    };
    format!("- Read at LBA {}: {} ({detail})\n", read.lba, read.outcome)
}

fn overlap_section(out: &mut String, r: &Report) {
    let Some(fact) = &r.findings.boundary_overlap else {
        return;
    };
    out.push_str("## Boundary and overlap reads\n\n");
    match &fact.value {
        Some(res) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n",
                fact.evidence.as_str(),
                fact.source
            ));
            out.push_str(&format!(
                "Media: {}\n\n",
                res.media_label.as_deref().unwrap_or("not labelled")
            ));
            out.push_str(&format!(
                "- Result: {} comparisons: {} disagreed\n",
                res.compared, res.mismatched
            ));
            if res.mismatched > 0 {
                out.push_str(
                    "\n| Kind | Position LBA | First differing LBA | Detail |\n|---|---|---|---|\n",
                );
                for c in res.comparisons.iter().filter(|c| !c.matched) {
                    let detail = match c.shift_frames {
                        Some(k) => format!("shifted by {k} frame(s)"),
                        None => "audio differed".to_string(),
                    };
                    out.push_str(&format!(
                        "| {} | {} | {} | {detail} |\n",
                        c.kind,
                        c.position_lba,
                        c.first_mismatch_lba.unwrap_or(c.first_lba)
                    ));
                }
                out.push('\n');
            }
            for note in &res.notes {
                out.push_str(&format!("- Note: {note}\n"));
            }
        }
        None => out.push_str(&format!("{}\n", unknown_line(fact))),
    }
    out.push('\n');
}

fn pregap_section(out: &mut String, r: &Report) {
    let fact = &r.findings.pregap_htoa;
    out.push_str("## Pregap and hidden track one audio\n\n");
    match &fact.value {
        Some(f) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                fact.evidence.as_str(),
                fact.source
            ));
            if let Some(read) = &f.read {
                out.push_str(&edge_read_line(read));
            }
            out.push_str(&format!(
                "- Hidden track one audio possible: {}\n",
                yes_no(f.htoa_candidate)
            ));
            for note in &f.notes {
                out.push_str(&format!("- Note: {note}\n"));
            }
        }
        None => out.push_str(&format!("{}\n", not_run_or_unknown(fact))),
    }
    out.push('\n');
}

fn lead_out_section(out: &mut String, r: &Report) {
    let fact = &r.findings.lead_out_overread;
    out.push_str("## Lead-out overread\n\n");
    match &fact.value {
        Some(f) => {
            out.push_str(&format!(
                "Evidence: {} (source: {})\n\n",
                fact.evidence.as_str(),
                fact.source
            ));
            if let Some(read) = &f.read {
                out.push_str(&edge_read_line(read));
            }
            for note in &f.notes {
                out.push_str(&format!("- Note: {note}\n"));
            }
        }
        None => out.push_str(&format!("{}\n", not_run_or_unknown(fact))),
    }
    out.push('\n');
}
