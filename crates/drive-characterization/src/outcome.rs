//! The exit status of a `report` run, decided in one place from the finished report.
//!
//! | Code | Meaning |
//! |---|---|
//! | 0 | completed, nothing wrong |
//! | 1 | completed with findings: a failed command, a repeat or overlap read that disagreed, or a requested test that could not finish |
//! | 3 | no readable disc (no media, or the table of contents could not be read) |
//! | 130 | cancelled; the report is partial |
//!
//! (2, a usage error, is decided before any report exists; no drive at all is also 3 but
//! happens before a report can be built.) Cancellation outranks no readable disc, which
//! outranks findings. A drive refusing an edge read is a normal capability answer, not a finding.

use drive_discovery::MediaState;

use crate::report::Report;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunVerdict {
    pub exit_code: u8,
    /// Why the code is not 0, one line each.
    pub reasons: Vec<String>,
}

pub fn judge(report: &Report) -> RunVerdict {
    if report.run_status == "cancelled" {
        return RunVerdict {
            exit_code: 130,
            reasons: vec!["the run was cancelled; the report is partial".to_string()],
        };
    }

    let mut no_disc = Vec::new();
    match &report.capabilities.media.value {
        MediaState::NoMedia => {
            no_disc.push("no readable disc: the drive reports no media".to_string())
        }
        MediaState::NotReady { key_name, .. } => no_disc.push(format!(
            "no readable disc: the drive is not ready ({key_name})"
        )),
        _ => {}
    }
    if report.disc.toc.value.is_none() {
        no_disc.push(format!(
            "no readable disc: the table of contents could not be read: {}",
            report.disc.toc.source
        ));
    }
    if !no_disc.is_empty() {
        return RunVerdict {
            exit_code: 3,
            reasons: no_disc,
        };
    }

    let mut findings = Vec::new();
    for failure in &report.command_failures {
        findings.push(format!("command failed: {}", failure.command));
    }
    if let Some(fact) = &report.findings.repeat_read_consistency {
        match &fact.value {
            None => findings.push(format!("repeat read: {}", fact.source)),
            Some(r) if !r.identical => findings.push(format!(
                "repeat read: {} sector(s) differed between passes",
                r.mismatched_sector_count
            )),
            Some(_) => {}
        }
    }
    if let Some(fact) = &report.findings.boundary_overlap {
        match &fact.value {
            None => findings.push(format!("overlap test: {}", fact.source)),
            Some(r) if r.mismatched > 0 => findings.push(format!(
                "overlap test: {} of {} comparisons disagreed",
                r.mismatched, r.compared
            )),
            Some(_) => {}
        }
    }
    if let Some(fact) = &report.findings.audio_cache {
        if fact.value.is_none() {
            findings.push(format!("cache test: {}", fact.source));
        }
    }
    if let Some(probe) = report
        .findings
        .c2_reliability
        .value
        .as_ref()
        .and_then(|a| a.probe.as_ref())
        .filter(|p| p.outcome == "failed")
    {
        findings.push(format!(
            "C2 probe could not be completed: {}",
            probe.detail.as_deref().unwrap_or("unknown reason")
        ));
    }
    let edge_failed = |read: Option<&crate::edges::EdgeReadRecord>| {
        read.filter(|r| r.outcome == "failed")
            .map(|r| r.detail.clone().unwrap_or_default())
    };
    if let Some(reason) = edge_failed(
        report
            .findings
            .pregap_htoa
            .value
            .as_ref()
            .and_then(|f| f.read.as_ref()),
    ) {
        findings.push(format!("pregap probe could not be completed: {reason}"));
    }
    if let Some(reason) = edge_failed(
        report
            .findings
            .lead_out_overread
            .value
            .as_ref()
            .and_then(|f| f.read.as_ref()),
    ) {
        findings.push(format!("lead-out probe could not be completed: {reason}"));
    }

    RunVerdict {
        exit_code: u8::from(!findings.is_empty()),
        reasons: findings,
    }
}
