use mmc_transport::{CancelToken, Cdb, Transport};
use serde::Serialize;

use crate::capabilities::{run, CommandRecord};
use crate::cdtext::{parse_cd_text, CdText};
use crate::evidence::{Evidence, Evidenced};
use crate::toc::{parse_toc, Toc};

/// Largest formatted TOC: 99 tracks plus the lead-out, 8 bytes each, plus the 4-byte header.
const TOC_ALLOC: usize = 804;
const CD_TEXT_ALLOC: usize = 4096;

/// The table of contents alone, for callers that do not need CD-Text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TocInfo {
    pub toc: Evidenced<Option<Toc>>,
    pub command_log: Vec<CommandRecord>,
}

/// What the drive reports about the disc currently in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiscInfo {
    pub toc: Evidenced<Option<Toc>>,
    pub cd_text: Evidenced<Option<CdText>>,
    pub command_log: Vec<CommandRecord>,
}

/// Read only the table of contents. CD-Text is a separate, much slower query on some drives
/// (about 6 seconds on the reference DUD1N), so callers that only need the track layout use this.
pub fn probe_toc<T: Transport + ?Sized>(transport: &T, cancel: &CancelToken) -> TocInfo {
    let mut log = Vec::new();
    let toc = match run(
        transport,
        cancel,
        &mut log,
        "READ TOC",
        Cdb::read_toc(0, false, 1, TOC_ALLOC as u16),
        TOC_ALLOC,
    )
    .and_then(|data| {
        parse_toc(&data).map_err(|e| format!("READ TOC response could not be parsed: {e}"))
    }) {
        Ok(toc) => Evidenced::new(Some(toc), Evidence::Advertised, "READ TOC (formatted TOC)"),
        Err(reason) => Evidenced::new(None, Evidence::Unknown, reason),
    };
    TocInfo {
        toc,
        command_log: log,
    }
}

/// Read the table of contents and CD-Text. A failed or unusable response becomes an `Unknown`
/// fact carrying the reason, and the other read still happens.
pub fn probe_disc<T: Transport + ?Sized>(transport: &T, cancel: &CancelToken) -> DiscInfo {
    let TocInfo {
        toc,
        command_log: mut log,
    } = probe_toc(transport, cancel);

    let cd_text = match run(
        transport,
        cancel,
        &mut log,
        "READ TOC (CD-Text)",
        Cdb::read_toc(5, false, 0, CD_TEXT_ALLOC as u16),
        CD_TEXT_ALLOC,
    )
    .and_then(|data| {
        parse_cd_text(&data).map_err(|e| format!("CD-Text response could not be parsed: {e}"))
    }) {
        Ok(text) if text.is_empty() => Evidenced::new(
            None,
            Evidence::Advertised,
            "drive reported no CD-Text on this disc",
        ),
        Ok(text) => Evidenced::new(
            Some(text),
            Evidence::Advertised,
            "READ TOC format 5 (CD-Text)",
        ),
        Err(reason) => Evidenced::new(None, Evidence::Unknown, reason),
    };

    DiscInfo {
        toc,
        cd_text,
        command_log: log,
    }
}
