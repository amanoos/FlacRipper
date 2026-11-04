//! Scanning a disc's Q sub-channel: where each track's pre-gap starts, each track's ISRC, and
//! the disc's catalogue number.
//!
//! Everything here is decided from frames whose CRC passed, with fixed limits on the reads, and
//! every answer says how sure it is: a value, `Absent` (looked, found none), or `Unreliable` /
//! `Unknown` with the reason. A frame is never guessed.

use thiserror::Error;

use crate::q::{abs_lba, is_valid_isrc, is_valid_mcn, QData, QError, QFrame, QTrack};
use crate::reader::{QSource, ReadError};

/// An audio track's number and the LBA of its index 01 (from the table of contents).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackStart {
    pub number: u8,
    pub lba: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscLayout {
    /// The audio tracks in disc order.
    pub tracks: Vec<TrackStart>,
    pub leadout: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Reads one pre-gap search may use.
    pub max_reads_per_pregap: u32,
    /// Sectors read to look for an ISRC or the catalogue number.
    pub window: u32,
    /// Further windows read when no catalogue number has been seen yet.
    pub extra_mcn_windows: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_reads_per_pregap: 64,
            window: 250,
            extra_mcn_windows: 3,
        }
    }
}

/// Where the pre-gap before a track starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pregap {
    /// The track's index 01 follows the previous track directly.
    None,
    /// Index 0 of this track starts at this LBA, found to the sector.
    Starts(u32),
    /// Could not be decided, and why.
    Unknown(String),
}

/// A value read from the disc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found<T> {
    /// Looked in enough sectors and the disc carries none.
    Absent,
    /// Seen in `frames` frames whose CRC passed, all the same, and well-formed.
    Present { value: T, frames: u32 },
    /// Seen, but not to be used, and why.
    Unreliable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackScan {
    pub number: u8,
    /// The pre-gap before this track.
    pub pregap: Pregap,
    pub isrc: Found<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub tracks: Vec<TrackScan>,
    pub mcn: Found<String>,
    /// How many read commands the scan used.
    pub reads: u32,
}

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("the disc layout cannot be scanned: {0}")]
    Layout(String),
    #[error("no sub-channel read succeeded: {0}")]
    NoData(String),
}

struct Counted<'a> {
    source: &'a mut dyn QSource,
    reads: u32,
    ok_reads: u32,
    last_error: String,
}

impl Counted<'_> {
    fn read(&mut self, lba: u32, count: u32) -> Result<Vec<Result<QFrame, QError>>, ReadError> {
        self.reads += 1;
        match self.source.read_q(lba, count) {
            Ok(frames) => {
                self.ok_reads += 1;
                Ok(frames)
            }
            Err(e) => {
                self.last_error = e.to_string();
                Err(e)
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Pos {
    lba: u32,
    track: QTrack,
    index: u8,
}

/// The first position frame among `frames` (sector `lba + i`), checked against the sector read.
fn first_position(lba: u32, frames: &[Result<QFrame, QError>]) -> Result<Option<Pos>, String> {
    for (i, frame) in frames.iter().enumerate() {
        let at = lba + i as u32;
        if let Ok(QFrame {
            data:
                QData::Position {
                    track,
                    index,
                    absolute_frames,
                    ..
                },
            ..
        }) = frame
        {
            let said = abs_lba(*absolute_frames);
            if said != i64::from(at) {
                return Err(format!(
                    "the Q time says sector {said} where sector {at} was read, so Q cannot be \
                     used to place the pre-gap"
                ));
            }
            return Ok(Some(Pos {
                lba: at,
                track: *track,
                index: *index,
            }));
        }
    }
    Ok(None)
}

/// The Q position of exactly this sector.
fn exact(c: &mut Counted, lba: u32) -> Result<Pos, String> {
    let frames = c.read(lba, 1).map_err(|e| e.to_string())?;
    match first_position(lba, &frames)? {
        Some(p) => Ok(p),
        None => Err(format!("the Q frame of sector {lba} could not be read")),
    }
}

/// The Q position of a sector strictly between `lo` and `hi`, as near `near` as can be read:
/// forward first (up to three further sectors), then backward.
fn near(c: &mut Counted, near: u32, lo: u32, hi: u32) -> Result<Pos, String> {
    let forward = 4.min(hi - near);
    if forward > 0 {
        let frames = c.read(near, forward).map_err(|e| e.to_string())?;
        if let Some(p) = first_position(near, &frames)? {
            return Ok(p);
        }
    }
    let back_from = near.saturating_sub(3).max(lo + 1);
    if back_from < near {
        let frames = c
            .read(back_from, near - back_from)
            .map_err(|e| e.to_string())?;
        if let Some(p) = first_position(back_from, &frames)? {
            return Ok(p);
        }
    }
    Err(format!("no readable Q frame near sector {near}"))
}

/// Whether a sector belongs to track `number` or later (index 0 of it, or the track itself).
fn reached(track: QTrack, number: u8) -> bool {
    match track {
        QTrack::Track(t) => t >= number,
        QTrack::LeadOut => true,
        QTrack::LeadIn => false,
    }
}

fn pregap_before(c: &mut Counted, layout: &DiscLayout, i: usize, limits: &Limits) -> Pregap {
    let unknown = |why: String| Pregap::Unknown(why);
    let number = layout.tracks[i].number;
    let start = layout.tracks[i].lba;
    if i == 0 && start == 0 {
        return Pregap::None;
    }
    let reads_before = c.reads;
    let hi = match exact(c, start) {
        Ok(p) => p,
        Err(e) => return unknown(e),
    };
    if !reached(hi.track, number) || hi.index != 1 {
        return unknown(format!(
            "the Q frame at the track's start says {:?} index {}, not track {number} index 1",
            hi.track, hi.index
        ));
    }
    let lo_lba = if i == 0 { 0 } else { layout.tracks[i - 1].lba };
    let mut lo = match exact(c, lo_lba) {
        Ok(p) => p,
        Err(e) => return unknown(e),
    };
    let mut hi = hi;
    if reached(lo.track, number) {
        if i == 0 {
            // Sector 0 is already track 1: the whole stretch before the start is its index 0.
            return if lo.index == 0 {
                Pregap::Starts(0)
            } else {
                unknown("the Q frame at sector 0 says index 1 before the track's start".into())
            };
        }
        return unknown(format!(
            "the Q frame at the previous track's start already names track {number}"
        ));
    }
    while hi.lba - lo.lba > 1 {
        if c.reads - reads_before > limits.max_reads_per_pregap {
            return unknown(format!(
                "more than {} reads were needed",
                limits.max_reads_per_pregap
            ));
        }
        let mid = lo.lba + (hi.lba - lo.lba) / 2;
        let p = match near(c, mid, lo.lba, hi.lba) {
            Ok(p) => p,
            Err(e) => return unknown(e),
        };
        if reached(p.track, number) {
            hi = p;
        } else {
            lo = p;
        }
    }
    if hi.lba == start {
        return Pregap::None;
    }
    if hi.index != 0 || hi.track != QTrack::Track(number) {
        return unknown(format!(
            "the first sector of track {number} in Q (sector {}) says {:?} index {}, not index 0",
            hi.lba, hi.track, hi.index
        ));
    }
    Pregap::Starts(hi.lba)
}

/// What a window of sectors showed: the ISRCs and catalogue numbers, and how many sectors had no
/// usable Q.
struct Window {
    isrc: Vec<String>,
    mcn: Vec<String>,
    bad: u32,
    sectors: u32,
    error: Option<String>,
}

fn read_window(c: &mut Counted, lba: u32, count: u32) -> Window {
    let mut w = Window {
        isrc: Vec::new(),
        mcn: Vec::new(),
        bad: 0,
        sectors: count,
        error: None,
    };
    match c.read(lba, count) {
        Ok(frames) => {
            for f in frames {
                match f {
                    Ok(QFrame {
                        data: QData::Isrc(v),
                        ..
                    }) => w.isrc.push(v),
                    Ok(QFrame {
                        data: QData::Mcn(v),
                        ..
                    }) => w.mcn.push(v),
                    Ok(_) => {}
                    Err(_) => w.bad += 1,
                }
            }
        }
        Err(e) => w.error = Some(e.to_string()),
    }
    w
}

/// The window of sectors read for a track: its middle, or all of it when it is short.
fn window_of(start: u32, end: u32, size: u32) -> (u32, u32) {
    let len = end.saturating_sub(start);
    if len <= size {
        (start, len.max(1))
    } else {
        (start + len / 2 - size / 2, size)
    }
}

/// Decide an ISRC or MCN from the values seen in frames that passed their CRC.
fn decide(
    values: &[String],
    valid: fn(&str) -> bool,
    what: &str,
    w_bad: u32,
    w_sectors: u32,
    zero: Option<&str>,
) -> Found<String> {
    if values.is_empty() {
        if w_bad * 2 > w_sectors {
            return Found::Unreliable(format!(
                "most of the sectors read ({w_bad} of {w_sectors}) failed their CRC, so the \
                 absence of a {what} cannot be claimed"
            ));
        }
        return Found::Absent;
    }
    let first = &values[0];
    if values.iter().any(|v| v != first) {
        return Found::Unreliable(format!("the frames disagree about the {what}"));
    }
    if zero == Some(first.as_str()) {
        return Found::Absent;
    }
    if !valid(first) {
        return Found::Unreliable(format!("{first:?} is not a well-formed {what}"));
    }
    if values.len() < 2 {
        return Found::Unreliable(format!("the {what} was seen in only one frame"));
    }
    Found::Present {
        value: first.clone(),
        frames: values.len() as u32,
    }
}

/// Scan the disc: the pre-gap before each track, each track's ISRC and the catalogue number.
pub fn scan_disc(
    source: &mut dyn QSource,
    layout: &DiscLayout,
    limits: &Limits,
) -> Result<Scan, ScanError> {
    if layout.tracks.is_empty() {
        return Err(ScanError::Layout("the disc has no audio track".into()));
    }
    let starts: Vec<u32> = layout.tracks.iter().map(|t| t.lba).collect();
    if starts.windows(2).any(|w| w[0] >= w[1]) || layout.leadout <= *starts.last().unwrap_or(&0) {
        return Err(ScanError::Layout(
            "the track starts are not in ascending order before the lead-out".into(),
        ));
    }
    let mut c = Counted {
        source,
        reads: 0,
        ok_reads: 0,
        last_error: String::new(),
    };
    let mut tracks = Vec::new();
    let mut mcn_values: Vec<String> = Vec::new();
    let mut mcn_bad = 0;
    let mut mcn_sectors = 0;
    for (i, t) in layout.tracks.iter().enumerate() {
        let pregap = pregap_before(&mut c, layout, i, limits);
        let end = layout.tracks.get(i + 1).map_or(layout.leadout, |n| n.lba);
        let (wl, wn) = window_of(t.lba, end, limits.window);
        let w = read_window(&mut c, wl, wn);
        let isrc = match &w.error {
            Some(e) => Found::Unreliable(format!("the window could not be read: {e}")),
            None => decide(&w.isrc, is_valid_isrc, "ISRC", w.bad, w.sectors, None),
        };
        mcn_values.extend(w.mcn);
        mcn_bad += w.bad;
        mcn_sectors += w.sectors;
        tracks.push(TrackScan {
            number: t.number,
            pregap,
            isrc,
        });
    }
    // A catalogue number appears about every hundred frames; if the windows so far showed none,
    // read a few more places before saying there is none.
    let mut extra = 0;
    while mcn_values.is_empty() && extra < limits.extra_mcn_windows {
        let t = &layout.tracks[extra as usize % layout.tracks.len()];
        let end = layout
            .tracks
            .iter()
            .find(|n| n.lba > t.lba)
            .map_or(layout.leadout, |n| n.lba);
        let len = end - t.lba;
        let quarter = t.lba + len / 4 + len / 2 * (extra / layout.tracks.len() as u32 % 2);
        let size = limits.window.min(end - quarter).max(1);
        let w = read_window(&mut c, quarter, size);
        mcn_values.extend(w.mcn);
        mcn_bad += w.bad;
        mcn_sectors += w.sectors;
        extra += 1;
    }
    if c.ok_reads == 0 {
        return Err(ScanError::NoData(c.last_error));
    }
    mark_shared_isrcs(&mut tracks);
    let mcn = decide(
        &mcn_values,
        is_valid_mcn,
        "catalogue number",
        mcn_bad,
        mcn_sectors,
        Some("0000000000000"),
    );
    Ok(Scan {
        tracks,
        mcn,
        reads: c.reads,
    })
}

/// An ISRC identifies one recording. When the same value is read on more than one track (some
/// pressings carry a single ISRC across the whole disc) it is not a per-track fact, so it is not
/// used for any of those tracks.
fn mark_shared_isrcs(tracks: &mut [TrackScan]) {
    let shared: Vec<String> = tracks
        .iter()
        .filter_map(|t| match &t.isrc {
            Found::Present { value, .. } => Some(value.clone()),
            _ => None,
        })
        .filter(|v| {
            tracks
                .iter()
                .filter(|t| matches!(&t.isrc, Found::Present { value, .. } if value == v))
                .count()
                > 1
        })
        .collect();
    for value in shared {
        let numbers: Vec<String> = tracks
            .iter()
            .filter(|t| matches!(&t.isrc, Found::Present { value: v, .. } if *v == value))
            .map(|t| t.number.to_string())
            .collect();
        let why = format!(
            "the same ISRC {value} is read on tracks {}; an ISRC identifies one recording, so it is not used for any of them",
            numbers.join(", ")
        );
        for t in tracks.iter_mut() {
            if matches!(&t.isrc, Found::Present { value: v, .. } if *v == value) {
                t.isrc = Found::Unreliable(why.clone());
            }
        }
    }
}
