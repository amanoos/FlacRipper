//! The messages between the desktop window and the engine, and the code that answers them.
//!
//! The page sends one JSON request per message and gets exactly one JSON reply. This module
//! checks every request strictly (unknown fields, wrong version, bad values are refused) and
//! hands the work to a `Backend`, so the tests need no drive and no window. The page is only
//! presentation: it can ask what the drive and disc are, never do anything the command line
//! cannot.
//!
//! Protocol version 1: `list_drives`, `read_disc`, `get_settings`, `set_settings`, `plan_lookup`,
//! `lookup`, `lookup_more`, `choose_names`, `plan_rip`, `start`, `cancel`, `open_folder`, `get_cover`,
//! `get_profiles`, `rebuild_profiles` and `set_offset`, and for the export `list_albums`,
//! `list_sound_profiles`, `plan_export` and `start_export`; and the events a running job pushes to
//! the page. See `docs/ipc-protocol.md`.

use drive_discovery::Toc;
use flac_output::BitDepth;
use musicbrainz::Candidate;

use crate::sources::{lookup_chain, Source, Sourced, ORDER};
use serde_json::{json, Map, Value};

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::album_list::{list_albums, AlbumList};
use crate::auto_cmd::{self, AutoArgs, AutoOutcome};
use crate::cover_store::{Pending, StagedView};
use crate::enhance_cmd;
use crate::estimate::{self, Basis, History};
use crate::events::{Event, EventSink};
use crate::export_job::{self, ExportChoice, ExportPlanView};
use crate::jobs::{throttled, JobRunner};
use crate::live_eta::{EtaTracker, LiveEta};
use crate::names;
use crate::profile::{self, DiscCheck, ProfileStore, Profiles};
use crate::settings::{Settings, SettingsStore, Update};

pub const PROTOCOL_VERSION: u32 = 1;
/// Requests are small; anything bigger is refused unread.
pub const MAX_REQUEST_BYTES: usize = 16 * 1024;

/// An optical drive as the page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveView {
    pub letter: char,
    pub vendor: String,
    pub product: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackView {
    pub number: u8,
    pub is_audio: bool,
    pub start_lba: u32,
    pub length_sectors: Option<u32>,
}

/// What the disc in a drive is, from its table of contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscView {
    /// `audio`, `mixed` (audio and data tracks) or `data`.
    pub state: &'static str,
    pub tracks: Vec<TrackView>,
    pub leadout_lba: Option<u32>,
    /// The drive's offset situation in plain words.
    pub offset_note: String,
}

impl DiscView {
    pub fn from_toc(toc: &Toc, offset_note: String) -> DiscView {
        let audio = toc.tracks.iter().filter(|t| t.is_audio).count();
        let state = if audio == 0 {
            "data"
        } else if audio == toc.tracks.len() {
            "audio"
        } else {
            "mixed"
        };
        DiscView {
            state,
            tracks: toc
                .tracks
                .iter()
                .map(|t| TrackView {
                    number: t.number,
                    is_audio: t.is_audio,
                    start_lba: t.lba_start,
                    length_sectors: t.length_sectors,
                })
                .collect(),
            leadout_lba: toc.leadout_lba,
            offset_note,
        }
    }
}

/// One release MusicBrainz lists for the disc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateView {
    /// The number within its own source's list.
    pub index: usize,
    /// Which lookup found it, as `choose_names` takes it.
    pub source: Source,
    /// Where the names come from, in words for the person.
    pub from: String,
    pub approximate: bool,
    pub release_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub country: Option<String>,
    pub barcode: Option<String>,
    pub labels: Vec<String>,
    pub format: Option<String>,
    pub disc: u32,
    pub disc_total: u32,
    pub track_count: usize,
}

impl From<&Candidate> for CandidateView {
    fn from(c: &Candidate) -> Self {
        CandidateView {
            index: c.index,
            source: Source::MusicBrainz,
            from: Source::MusicBrainz.label().to_string(),
            approximate: c.approximate,
            release_id: c.release_id.clone(),
            title: c.title.clone(),
            artist: c.artist.clone(),
            date: c.date.clone(),
            country: c.country.clone(),
            barcode: c.barcode.clone(),
            labels: c.labels.clone(),
            format: c.format.clone(),
            disc: c.disc,
            disc_total: c.disc_total,
            track_count: c.tracks.len(),
        }
    }
}

impl From<&musicbrainz::SearchHit> for CandidateView {
    fn from(h: &musicbrainz::SearchHit) -> Self {
        CandidateView {
            index: h.index,
            source: Source::MusicBrainz,
            from: Source::MusicBrainz.label().to_string(),
            // Found by name: nothing says this release is this very disc.
            approximate: true,
            release_id: Some(h.release_id.clone()),
            title: h.title.clone(),
            artist: h.artist.clone(),
            date: h.date.clone(),
            country: h.country.clone(),
            barcode: h.barcode.clone(),
            labels: h.labels.clone(),
            format: h.format.clone(),
            disc: 1,
            disc_total: h.disc_total,
            track_count: h.track_count,
        }
    }
}

impl From<&Sourced> for CandidateView {
    fn from(s: &Sourced) -> Self {
        CandidateView {
            source: Source::Ctdb,
            from: format!("{} ({})", Source::Ctdb.label(), s.provider),
            ..CandidateView::from(&s.candidate)
        }
    }
}

/// What the disc lookup came to: the candidates of the first source that had any, and why the
/// sources before it had none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamesView {
    pub candidates: Vec<CandidateView>,
    pub notes: Vec<String>,
    /// The disc has names already that are not the only release listed, so the page must not
    /// keep that release by itself.
    pub keep_names: bool,
}

/// The release the person chose, as written to the album file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenView {
    pub album_path: String,
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub tracks: Vec<(u8, String)>,
}

/// Sends one JSON text to the page (an event of a running job).
pub type Emit = Arc<dyn Fn(String) + Send + Sync>;

/// What the person chose on the Rip screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobOptions {
    pub drive: char,
    pub flac_level: u8,
    pub cover: bool,
    pub cue: bool,
    pub subchannel: bool,
}

/// How long a rip is expected to take, in whole seconds, and where the figure comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstimateView {
    pub sectors: u32,
    pub read_seconds: u32,
    pub encode_seconds: u32,
    pub scan_seconds: u32,
    pub total_seconds: u32,
    /// `history` (this drive's earlier rips) or `typical`.
    pub basis_kind: &'static str,
    pub basis_samples: Option<usize>,
    pub basis_words: String,
}

impl EstimateView {
    pub fn from_estimate(e: &estimate::Estimate) -> Self {
        let whole = |s: f64| s.round().max(0.0) as u32;
        let (basis_kind, basis_samples) = match e.basis {
            Basis::History { samples } => ("history", Some(samples)),
            Basis::Typical => ("typical", None),
        };
        EstimateView {
            sectors: e.sectors,
            read_seconds: whole(e.read_seconds),
            encode_seconds: whole(e.encode_seconds),
            scan_seconds: whole(e.scan_seconds),
            total_seconds: whole(e.total_seconds),
            basis_kind,
            basis_samples,
            basis_words: e.basis.words(),
        }
    }
}

/// What a rip would do and send, shown before it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RipPlanView {
    /// How long it is expected to take, for a clean disc.
    pub estimate: Option<EstimateView>,
    /// Network requests the rip would send: host and purpose. Empty when it sends none.
    pub requests: Vec<(String, String)>,
    /// Names chosen earlier are used (tags, file names, CUE sheet).
    pub uses_names: bool,
    pub notes: Vec<String>,
}

/// What a separate cover lookup would send, shown before it is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverPlanView {
    /// The request that would be sent: host and purpose. Empty when none would be.
    pub requests: Vec<(String, String)>,
    /// A cover for this disc is already saved (no request is needed).
    pub have_cover: bool,
    pub notes: Vec<String>,
}

/// What a separate cover lookup came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverFetchView {
    /// `saved` (the Cover Art Archive answered and the picture was saved), `already_saved` (one was
    /// there; nothing was sent) or `none` (the Cover Art Archive has no front cover for the release).
    pub state: &'static str,
    pub detail: String,
    /// The picture, as a `data:` URL, when there is one to show.
    pub data_url: Option<String>,
}

/// What a rip with the cover option does about the cover: the request it would send, or a note.
fn rip_cover_plan(
    uses_names: bool,
    no_release: bool,
    have_cover: bool,
) -> (Option<(String, String)>, Option<String>) {
    if have_cover {
        let note = "The cover already saved for this disc is used; no cover request is sent.";
        (None, Some(note.to_string()))
    } else if uses_names && no_release {
        (
            None,
            Some(format!("No cover will be fetched: {NO_RELEASE}")),
        )
    } else if uses_names {
        let request = (
            COVER_REQUEST_HOST.to_string(),
            COVER_REQUEST_PURPOSE.to_string(),
        );
        (Some(request), None)
    } else {
        let note = "No cover will be fetched: no names were chosen, and the cover comes from the \
                    chosen MusicBrainz release.";
        (None, Some(note.to_string()))
    }
}

const NO_RELEASE: &str =
    "the names chosen for this disc have no MusicBrainz release, so there is no release to ask \
     about. You can drop your own picture on the window.";

/// Whether the album file can be read and names no MusicBrainz release. A file that cannot be
/// read is left for the rip or the cover lookup to report.
fn names_lack_release(album: &std::path::Path) -> bool {
    crate::metadata_cmd::load_album(album, None)
        .is_ok_and(|(album, _)| album.musicbrainz_release_id.is_none())
}

/// The one request a cover lookup sends, in words the page shows before asking.
const COVER_REQUEST_HOST: &str = "coverartarchive.org";
const COVER_REQUEST_PURPOSE: &str =
    "one front-cover lookup for the chosen release (it may redirect to archive.org); \
     this program's name and contact web address go in the request header";

/// Where answers come from: the real drives, or a fake in a test.
pub trait Backend {
    /// The cover picture stored for the disc in this drive, as a `data:` URL, or none. Decoration
    /// only; a cover that belongs to another disc is never returned.
    fn cover(&self, letter: char) -> Result<Option<String>, String>;
    /// Open the tray of this drive so the disc can be changed. Refused while a rip runs. Moves the
    /// tray only; it reads and writes nothing on the disc.
    fn eject(&self, letter: char) -> Result<(), String>;
    /// What a cover lookup would send, without sending it.
    fn plan_cover(&self, letter: char) -> Result<CoverPlanView, String>;
    /// Get the front cover of the chosen release now, apart from any rip, and save it in the
    /// disc's folder; a later rip then uses it as it is. The dispatcher calls this only after the
    /// page confirmed the request.
    fn fetch_cover(&self, letter: char) -> Result<CoverFetchView, String>;
    /// Check the file last dropped on the window, for the disc in this drive. Writes nothing.
    fn stage_cover(&self, letter: char) -> Result<StagedView, String>;
    /// Keep the staged picture as the disc's cover and return it as a `data:` URL. A cover the
    /// disc already has is replaced only with `replace`.
    fn apply_cover(&self, letter: char, replace: bool) -> Result<Option<String>, String>;
    /// Forget the staged picture.
    fn discard_cover(&self);
    /// Delete the disc's stored cover. False when it had none.
    fn remove_cover(&self, letter: char) -> Result<bool, String>;
    fn plan_rip(&self, letter: char, cover: bool, subchannel: bool) -> Result<RipPlanView, String>;
    /// Start the rip in the background and return at once; progress and the end arrive as
    /// events through `emit`. Refused while another rip runs.
    fn start_job(&self, options: JobOptions, emit: Emit) -> Result<(), String>;
    /// The ripped discs under the output folder, the last ripped first.
    fn albums(&self) -> Result<AlbumList, String>;
    /// The sound profiles, unusable files with their reason, and the folder for the person's own.
    fn sound_profiles(&self) -> (Vec<enhance::ListedProfile>, PathBuf);
    /// What an export would do. Writes nothing.
    fn plan_export(&self, choice: &ExportChoice) -> Result<ExportPlanView, String>;
    /// Start an export in the background, as [`Backend::start_job`] does a rip. An earlier export
    /// is replaced only with `replace`.
    fn start_export(&self, choice: &ExportChoice, replace: bool, emit: Emit) -> Result<(), String>;
    /// Ask the running rip or export to stop. False when none is running.
    fn cancel_job(&self) -> bool;
    /// Show the folder of the last finished rip, or of the last finished export, to the person.
    fn open_folder(&self, export: bool) -> Result<String, String>;
    fn settings(&self) -> Result<Settings, String>;
    fn set_settings(&self, update: Update) -> Result<Settings, String>;
    /// Ask MusicBrainz about the disc in the drive (one request, or none if the answer is
    /// already saved). The dispatcher calls this only after the page confirmed the request.
    fn lookup_names(&self, letter: char) -> Result<NamesView, String>;
    /// Ask one of the other sources about the disc, because the person found none of the
    /// releases listed so far to be right.
    fn lookup_more(&self, letter: char, source: Source) -> Result<Vec<CandidateView>, String>;
    /// Keep candidate `index` (from 1) as the disc's names.
    fn choose_names(
        &self,
        letter: char,
        source: Source,
        index: usize,
    ) -> Result<ChosenView, String>;
    /// Search MusicBrainz for releases whose title matches `text` as a pattern and that have as
    /// many tracks as the disc (one request, always). The dispatcher calls this only after the
    /// page said the person typed the text and pressed the button that sends it.
    fn search_names(&self, letter: char, text: &str) -> Result<Vec<CandidateView>, String>;
    /// Keep result `index` (from 1) of the last search as the disc's names; asks MusicBrainz once
    /// for that release's track list unless it is already saved.
    fn choose_found(&self, letter: char, index: usize) -> Result<ChosenView, String>;
    /// The release at the address (or ID) the person pasted, as a candidate for the disc: one
    /// request to MusicBrainz for that release, unless it is already saved. The dispatcher calls
    /// this only after the page said the person pasted it and pressed the button that sends it.
    fn lookup_release(&self, letter: char, text: &str) -> Result<CandidateView, String>;
    /// Keep the release [`Backend::lookup_release`] found as the disc's names. Sends nothing.
    fn choose_release(&self, letter: char, release_id: &str) -> Result<ChosenView, String>;
    fn list_drives(&self) -> Vec<DriveView>;
    /// The disc in the drive, or why there is none to describe (no disc, not ready, ...).
    fn read_disc(&self, letter: char) -> Result<DiscView, String>;
    /// The profile of the optical drives. The first time (nothing saved yet) it is built from
    /// what each drive reports about itself and saved; later it is read, a drive that is new is
    /// added, and a drive waiting for its disc check gets it when a disc is in it.
    fn profiles(&self) -> Result<Profiles, String>;
    /// Build every drive's profile again, keeping each drive's offset and finished disc check.
    fn rebuild_profiles(&self) -> Result<Profiles, String>;
    /// Set (or clear, with `None`) the read offset used when ripping with this drive.
    fn set_drive_offset(&self, key: &str, samples: Option<i32>) -> Result<Profiles, String>;
}

/// The profiles as the page gets them: every fact as the profile holds it, and the offset in
/// plain words (whether a recorded measurement validates it comes from the same rule the rip uses).
fn profiles_json(p: &Profiles) -> Value {
    let drives: Vec<Value> = p
        .drives
        .iter()
        .map(|d| {
            let identity = (d.vendor.clone(), d.product.clone(), d.revision.clone());
            let (_, validated, note) = auto_cmd::resolve_offset(d.offset, Some(&identity));
            json!({
                "key": d.key,
                "vendor": d.vendor,
                "product": d.product,
                "revision": d.revision,
                "letter": d.last_letter,
                "profiled_utc": d.profiled_utc,
                "usable": d.usable,
                "reasons": d.reasons,
                "advertised": {
                    "cd_da_commands": d.advertised.cd_da_commands,
                    "c2_pointers": d.advertised.c2_pointers,
                    "stream_accurate": d.advertised.stream_accurate,
                    "cd_text": d.advertised.cd_text,
                    "profiles": d.advertised.profiles,
                },
                "disc_check": {
                    "status": d.disc_check.status,
                    "detail": d.disc_check.detail,
                },
                "offset": d.offset,
                "offset_validated": validated,
                "offset_note": note,
            })
        })
        .collect();
    json!({ "drives": drives })
}

fn drive_json(d: &DriveView) -> Value {
    json!({
        "letter": d.letter.to_string(),
        "vendor": d.vendor,
        "product": d.product,
        "revision": d.revision,
    })
}

fn disc_json(d: &DiscView) -> Value {
    json!({
        "state": d.state,
        "tracks": d.tracks.iter().map(|t| json!({
            "number": t.number,
            "is_audio": t.is_audio,
            "start_lba": t.start_lba,
            "length_sectors": t.length_sectors,
        })).collect::<Vec<_>>(),
        "leadout_lba": d.leadout_lba,
        "offset_note": d.offset_note,
    })
}

fn settings_json(s: &Settings) -> Value {
    json!({ "out_dir": s.out_dir, "contact": s.contact })
}

fn candidate_json(c: &CandidateView) -> Value {
    json!({
        "index": c.index,
        "source": c.source.key(),
        "from": c.from,
        "approximate": c.approximate,
        "release_id": c.release_id,
        "title": c.title,
        "artist": c.artist,
        "date": c.date,
        "country": c.country,
        "barcode": c.barcode,
        "labels": c.labels,
        "format": c.format,
        "disc": c.disc,
        "disc_total": c.disc_total,
        "track_count": c.track_count,
    })
}

fn chosen_json(c: &ChosenView) -> Value {
    json!({
        "album_path": c.album_path,
        "title": c.title,
        "artist": c.artist,
        "date": c.date,
        "tracks": c.tracks.iter().map(|(n, t)| json!({"number": n, "title": t})).collect::<Vec<_>>(),
        "note": "A draft built from MusicBrainz data, not checked against the disc.",
    })
}

/// An event of a running job as the text the page receives. Events carry no `id`.
pub fn event_json(event: &Event) -> String {
    let mut value = match event {
        Event::TrackStart {
            track,
            first_lba,
            last_lba,
            sectors,
        } => json!({"event": "track_start", "track": track, "first_lba": first_lba,
                    "last_lba": last_lba, "sectors": sectors}),
        Event::Pass {
            track,
            pass,
            done,
            total,
        } => {
            json!({"event": "progress", "track": track, "pass": pass, "done": done, "total": total})
        }
        Event::Retry { track, lba } => json!({"event": "retry", "track": track, "lba": lba}),
        Event::Encoding { track } => json!({"event": "encoding", "track": track}),
        Event::Step {
            name,
            state,
            detail,
        } => json!({"event": "step", "name": name, "state": state, "detail": detail}),
        Event::TrackDone { track, status } => {
            json!({"event": "track_done", "track": track, "status": status})
        }
        Event::Eta {
            elapsed,
            remaining,
            estimating,
            speed_tenths,
            permille,
        } => json!({
            "event": "eta",
            "elapsed": elapsed,
            "remaining": remaining,
            "estimating": estimating,
            "speed_x": speed_tenths.map(|t| f64::from(t) / 10.0),
            "fraction": f64::from(*permille) / 1000.0,
        }),
        Event::Note(text) => json!({"event": "note", "text": text}),
    };
    value["v"] = json!(PROTOCOL_VERSION);
    value.to_string()
}

/// The last event of a rip that ran: the disc state and what was written, or why it stopped.
pub fn end_json(out: &AutoOutcome, took_seconds: u32) -> String {
    end_json_with(out, took_seconds, &[])
}

/// Like [`end_json`], with the activity report: what each finished track took and how much
/// smaller its FLAC file is than the audio it holds.
pub fn end_json_with(
    out: &AutoOutcome,
    took_seconds: u32,
    timings: &[crate::rip_activity::TrackTiming],
) -> String {
    match (&out.summary, &out.summary_path) {
        (Some(summary), path) => json!({
            "v": PROTOCOL_VERSION,
            "event": "finished",
            "state": summary.state,
            "state_text": summary.state_text,
            "run_status": summary.run_status,
            "run_text": summary.run_text(),
            "exit_code": out.exit_code,
            "summary_path": path.as_ref().map(|p| p.display().to_string()),
            "album_dir": path.as_ref().and_then(|p| p.parent()).map(|p| p.display().to_string()),
            "tracks": summary.tracks.iter().map(|t| json!({
                "number": t.number, "status": t.status, "flac_ok": t.flac_ok,
                "flac_check": t.flac_check_text(),
                "database_match": t.database_match, "file": t.file,
            })).collect::<Vec<_>>(),
            "steps": summary.steps.iter().map(|s| json!({
                "name": s.name, "outcome": s.outcome, "detail": s.detail,
            })).collect::<Vec<_>>(),
            "requests": summary.requests.iter()
                .map(|r| json!({"host": r.host, "purpose": r.purpose}))
                .collect::<Vec<_>>(),
            "offset_validated": summary.offset_validated,
            "took_seconds": took_seconds,
            "note": summary.note,
            "failed_tracks": out.failed.iter()
                .map(|f| json!({"number": f.number, "reason": f.reason}))
                .collect::<Vec<_>>(),
            "activity": crate::rip_activity::report_json(
                timings,
                path.as_ref().and_then(|p| p.parent()),
                &summary.tracks.iter().map(|t| (t.number, t.file.clone())).collect::<Vec<_>>(),
            ),
        })
        .to_string(),
        (None, _) => stopped_json(
            if out.exit_code == 2 {
                "needs_choice"
            } else {
                "failed"
            },
            out.end_message.as_deref().unwrap_or(out.text.trim()),
        ),
    }
}

/// Tells the page that files were dropped on the window; it carries nothing about them.
pub fn dropped_json() -> String {
    json!({"v": PROTOCOL_VERSION, "event": "dropped"}).to_string()
}

/// The last event of a rip that did not produce a disc summary.
pub fn stopped_json(kind: &str, message: &str) -> String {
    json!({"v": PROTOCOL_VERSION, "event": "stopped", "kind": kind, "message": message}).to_string()
}

fn reply_ok(id: u64, result: Value) -> String {
    json!({"v": PROTOCOL_VERSION, "id": id, "ok": true, "result": result}).to_string()
}

fn reply_err(id: Option<u64>, message: &str) -> String {
    json!({"v": PROTOCOL_VERSION, "id": id, "ok": false, "error": message}).to_string()
}

/// One letter, `A` to `Z` (either case); anything else is refused.
fn drive_letter(value: &Value) -> Result<char, String> {
    let text = value.as_str().ok_or("drive must be a string")?;
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => Ok(c.to_ascii_uppercase()),
        _ => Err("drive must be a single letter such as G".to_string()),
    }
}

fn only_keys(object: &Map<String, Value>, allowed: &[&str]) -> Result<(), String> {
    match object.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!("unknown field {k:?}")),
        None => Ok(()),
    }
}

/// The album, sound profile and bit depth of an export request.
fn export_choice(object: &Map<String, Value>) -> Result<ExportChoice, String> {
    let text = |key: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("{key} must be an id as text"))
    };
    Ok(ExportChoice {
        album: text("album")?,
        profile: text("profile")?,
        bits: match object.get("bits").and_then(Value::as_u64) {
            Some(16) => BitDepth::Sixteen,
            Some(24) => BitDepth::TwentyFour,
            _ => return Err("bits must be 16 or 24".to_string()),
        },
    })
}

/// Answer one request, with no way to push events (the job requests are refused to start
/// nothing: use [`handle_with`] when a page is listening).
pub fn handle(backend: &dyn Backend, text: &str) -> String {
    handle_with(backend, text, &(Arc::new(|_| {}) as Emit))
}

/// Answer one request. Always returns a reply, never panics on bad input. A running job's
/// events go to `emit`.
pub fn handle_with(backend: &dyn Backend, text: &str, emit: &Emit) -> String {
    if text.len() > MAX_REQUEST_BYTES {
        return reply_err(None, "the request is too large");
    }
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(text) else {
        return reply_err(None, "the request is not a JSON object");
    };
    let Some(id) = object.get("id").and_then(Value::as_u64) else {
        return reply_err(None, "the request needs a numeric id");
    };
    if object.get("v").and_then(Value::as_u64) != Some(u64::from(PROTOCOL_VERSION)) {
        return reply_err(Some(id), "unsupported protocol version");
    }
    let Some(kind) = object.get("type").and_then(Value::as_str) else {
        return reply_err(Some(id), "the request needs a type");
    };
    match kind {
        "list_drives" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type"]) {
                return reply_err(Some(id), &e);
            }
            let drives: Vec<Value> = backend.list_drives().iter().map(drive_json).collect();
            reply_ok(id, json!({ "drives": drives }))
        }
        "read_disc" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive"]) {
                return reply_err(Some(id), &e);
            }
            let Some(drive) = object.get("drive") else {
                return reply_err(Some(id), "read_disc needs a drive");
            };
            match drive_letter(drive) {
                Err(e) => reply_err(Some(id), &e),
                Ok(letter) => match backend.read_disc(letter) {
                    Ok(disc) => reply_ok(id, disc_json(&disc)),
                    Err(e) => reply_err(Some(id), &e),
                },
            }
        }
        "get_settings" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type"]) {
                return reply_err(Some(id), &e);
            }
            match backend.settings() {
                Ok(s) => reply_ok(id, settings_json(&s)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "set_settings" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "out_dir", "contact"]) {
                return reply_err(Some(id), &e);
            }
            let text = |key: &str| match object.get(key) {
                None => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.clone())),
                Some(_) => Err(format!("{key} must be a string")),
            };
            let update = match (text("out_dir"), text("contact")) {
                (Ok(out_dir), Ok(contact)) => Update { out_dir, contact },
                (Err(e), _) | (_, Err(e)) => return reply_err(Some(id), &e),
            };
            match backend.set_settings(update) {
                Ok(s) => reply_ok(id, settings_json(&s)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "plan_lookup" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive"]) {
                return reply_err(Some(id), &e);
            }
            if let Err(e) = object
                .get("drive")
                .ok_or_else(|| "plan_lookup needs a drive".to_string())
                .and_then(drive_letter)
            {
                return reply_err(Some(id), &e);
            }
            // A contact is always available: the one saved in Settings, else the built-in
            // project page. MusicBrainz needs no registration. The field stays for the page.
            reply_ok(
                id,
                json!({
                    "requests": [{
                        "host": "musicbrainz.org",
                        "purpose": "one lookup by disc ID: sends the disc's table of contents, \
                                    and this program's name and contact web address in the \
                                    request header",
                    }, {
                        "host": "db.cue.tools",
                        "purpose": "only if MusicBrainz cannot name the disc: one lookup, sends \
                                    the disc's table of contents and this program's name",
                    }],
                    "contact_set": true,
                }),
            )
        }
        "lookup" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "confirmed"]) {
                return reply_err(Some(id), &e);
            }
            // Nothing is sent unless the page says the person has seen the requests and agreed.
            if object.get("confirmed") != Some(&Value::Bool(true)) {
                return reply_err(
                    Some(id),
                    "a lookup needs confirmed:true after the person has seen the requests",
                );
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "lookup needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            match backend.lookup_names(letter) {
                Ok(names) => reply_ok(
                    id,
                    json!({
                        "candidates": names.candidates.iter().map(candidate_json).collect::<Vec<_>>(),
                        "notes": names.notes,
                        "keep_names": names.keep_names,
                    }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "lookup_more" => {
            let keys = ["v", "id", "type", "drive", "source", "confirmed"];
            if let Err(e) = only_keys(&object, &keys) {
                return reply_err(Some(id), &e);
            }
            if object.get("confirmed") != Some(&Value::Bool(true)) {
                return reply_err(
                    Some(id),
                    "asking another source needs confirmed:true after the person pressed the button",
                );
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "lookup_more needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let source = match object
                .get("source")
                .and_then(Value::as_str)
                .and_then(Source::from_key)
            {
                Some(s) if s != Source::MusicBrainz => s,
                _ => return reply_err(Some(id), "source must be another source, such as \"ctdb\""),
            };
            match backend.lookup_more(letter, source) {
                Ok(list) => reply_ok(
                    id,
                    json!({ "candidates": list.iter().map(candidate_json).collect::<Vec<_>>() }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "search_names" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "text", "confirmed"]) {
                return reply_err(Some(id), &e);
            }
            // The typed words go to MusicBrainz: only after the person pressed the button that
            // says so.
            if object.get("confirmed") != Some(&Value::Bool(true)) {
                return reply_err(
                    Some(id),
                    "a search needs confirmed:true after the person typed the text and pressed Search",
                );
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "search_names needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let text = match object.get("text").and_then(Value::as_str) {
                Some(t) if !t.trim().is_empty() && t.chars().count() <= 120 => t,
                _ => {
                    return reply_err(
                        Some(id),
                        "text must be an album name of 1 to 120 characters",
                    )
                }
            };
            match backend.search_names(letter, text) {
                Ok(list) => reply_ok(
                    id,
                    json!({ "candidates": list.iter().map(candidate_json).collect::<Vec<_>>() }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "choose_found" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "index", "confirmed"])
            {
                return reply_err(Some(id), &e);
            }
            // Choosing a search result asks MusicBrainz once more, for that release's tracks.
            if object.get("confirmed") != Some(&Value::Bool(true)) {
                return reply_err(
                    Some(id),
                    "choosing a search result needs confirmed:true after the person pressed the button",
                );
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "choose_found needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let index = match object.get("index").and_then(Value::as_u64) {
                Some(i) if (1..=1000).contains(&i) => i as usize,
                _ => return reply_err(Some(id), "index must be a number from 1 to 1000"),
            };
            match backend.choose_found(letter, index) {
                Ok(c) => reply_ok(id, chosen_json(&c)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "lookup_release" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "text", "confirmed"]) {
                return reply_err(Some(id), &e);
            }
            // The release's ID goes to MusicBrainz: only after the person pressed the button that
            // says so.
            if object.get("confirmed") != Some(&Value::Bool(true)) {
                return reply_err(
                    Some(id),
                    "a release lookup needs confirmed:true after the person pasted the address and pressed the button",
                );
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "lookup_release needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let text = match object.get("text").and_then(Value::as_str) {
                Some(t) if !t.trim().is_empty() && t.chars().count() <= 300 => t,
                _ => {
                    return reply_err(
                        Some(id),
                        "text must be a release address or ID of 1 to 300 characters",
                    )
                }
            };
            match backend.lookup_release(letter, text) {
                Ok(c) => reply_ok(
                    id,
                    json!({ "candidates": [candidate_json(&c)], "notes": [] }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "choose_release" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "release_id"]) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "choose_release needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let release_id = match object.get("release_id").and_then(Value::as_str) {
                Some(r) if r.len() == 36 => r,
                _ => {
                    return reply_err(Some(id), "release_id must be a release ID of 36 characters")
                }
            };
            match backend.choose_release(letter, release_id) {
                Ok(c) => reply_ok(id, chosen_json(&c)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "choose_names" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "source", "index"]) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "choose_names needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let index = match object.get("index").and_then(Value::as_u64) {
                Some(i) if (1..=1000).contains(&i) => i as usize,
                _ => return reply_err(Some(id), "index must be a number from 1 to 1000"),
            };
            let source = match object.get("source") {
                None => Source::MusicBrainz,
                Some(v) => match v.as_str().and_then(Source::from_key) {
                    Some(s) => s,
                    None => return reply_err(Some(id), "source is not one this program asks"),
                },
            };
            match backend.choose_names(letter, source, index) {
                Ok(c) => reply_ok(id, chosen_json(&c)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "plan_rip" => {
            if let Err(e) = only_keys(
                &object,
                &["v", "id", "type", "drive", "cover", "subchannel"],
            ) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "plan_rip needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let Some(cover) = object.get("cover").and_then(Value::as_bool) else {
                return reply_err(Some(id), "cover must be true or false");
            };
            let Some(subchannel) = object.get("subchannel").and_then(Value::as_bool) else {
                return reply_err(Some(id), "subchannel must be true or false");
            };
            match backend.plan_rip(letter, cover, subchannel) {
                Ok(p) => reply_ok(
                    id,
                    json!({
                        "estimate": p.estimate.as_ref().map(|e| json!({
                            "sectors": e.sectors,
                            "read_seconds": e.read_seconds,
                            "encode_seconds": e.encode_seconds,
                            "scan_seconds": e.scan_seconds,
                            "total_seconds": e.total_seconds,
                            "basis": {"kind": e.basis_kind, "samples": e.basis_samples},
                            "basis_words": e.basis_words,
                        })),
                        "requests": p.requests.iter()
                            .map(|(h, why)| json!({"host": h, "purpose": why}))
                            .collect::<Vec<_>>(),
                        "uses_names": p.uses_names,
                        "notes": p.notes,
                    }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "start" => {
            if let Err(e) = only_keys(
                &object,
                &[
                    "v",
                    "id",
                    "type",
                    "drive",
                    "flac_level",
                    "cover",
                    "cue",
                    "subchannel",
                    "confirmed",
                ],
            ) {
                return reply_err(Some(id), &e);
            }
            let flag = |key: &str| {
                object
                    .get(key)
                    .and_then(Value::as_bool)
                    .ok_or_else(|| format!("{key} must be true or false"))
            };
            let letter = match object
                .get("drive")
                .ok_or_else(|| "start needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let flac_level = match object.get("flac_level").and_then(Value::as_u64) {
                Some(l) if l <= 8 => l as u8,
                _ => return reply_err(Some(id), "flac_level must be a number from 0 to 8"),
            };
            let (cover, cue, subchannel) = match (flag("cover"), flag("cue"), flag("subchannel")) {
                (Ok(a), Ok(b), Ok(c)) => (a, b, c),
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return reply_err(Some(id), &e),
            };
            match object.get("confirmed") {
                None | Some(Value::Bool(_)) => {}
                Some(_) => return reply_err(Some(id), "confirmed must be true or false"),
            }
            // A rip that sends a request (the cover) starts only after the person has seen it.
            if cover && object.get("confirmed") != Some(&Value::Bool(true)) {
                return reply_err(
                    Some(id),
                    "a rip with a cover needs confirmed:true after the person has seen the requests",
                );
            }
            let options = JobOptions {
                drive: letter,
                flac_level,
                cover,
                cue,
                subchannel,
            };
            match backend.start_job(options, emit.clone()) {
                Ok(()) => reply_ok(id, json!({ "started": true })),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "cancel" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type"]) {
                return reply_err(Some(id), &e);
            }
            reply_ok(id, json!({ "cancelled": backend.cancel_job() }))
        }
        "eject" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive"]) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "eject needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            match backend.eject(letter) {
                Ok(()) => reply_ok(id, json!({ "ejected": true })),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "plan_cover" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive"]) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "plan_cover needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            match backend.plan_cover(letter) {
                Ok(p) => reply_ok(
                    id,
                    json!({
                        "requests": p.requests.iter()
                            .map(|(h, why)| json!({"host": h, "purpose": why}))
                            .collect::<Vec<_>>(),
                        "have_cover": p.have_cover,
                        "notes": p.notes,
                    }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "fetch_cover" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "confirmed"]) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "fetch_cover needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            // The request goes out only after the person has seen it.
            if object.get("confirmed") != Some(&Value::Bool(true)) {
                return reply_err(
                    Some(id),
                    "fetch_cover needs confirmed:true after the person has seen the request",
                );
            }
            match backend.fetch_cover(letter) {
                Ok(v) => reply_ok(
                    id,
                    json!({ "state": v.state, "detail": v.detail, "data_url": v.data_url }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "stage_cover" | "remove_cover" | "apply_cover" => {
            let allowed: &[&str] = if kind == "apply_cover" {
                &["v", "id", "type", "drive", "replace"]
            } else {
                &["v", "id", "type", "drive"]
            };
            if let Err(e) = only_keys(&object, allowed) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| format!("{kind} needs a drive"))
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            let result = match kind {
                "stage_cover" => backend.stage_cover(letter).map(|s| {
                    json!({
                        "data_url": s.data_url, "media_type": s.media_type,
                        "width": s.width, "height": s.height, "bytes": s.bytes,
                        "has_current": s.has_current, "current": s.current,
                    })
                }),
                "remove_cover" => backend
                    .remove_cover(letter)
                    .map(|removed| json!({ "removed": removed })),
                _ => match object.get("replace").and_then(Value::as_bool) {
                    Some(replace) => backend
                        .apply_cover(letter, replace)
                        .map(|url| json!({ "data_url": url })),
                    None => Err("replace must be true or false".to_string()),
                },
            };
            match result {
                Ok(v) => reply_ok(id, v),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "discard_cover" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type"]) {
                return reply_err(Some(id), &e);
            }
            backend.discard_cover();
            reply_ok(id, json!({}))
        }
        "get_cover" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive"]) {
                return reply_err(Some(id), &e);
            }
            let letter = match object
                .get("drive")
                .ok_or_else(|| "get_cover needs a drive".to_string())
                .and_then(drive_letter)
            {
                Ok(l) => l,
                Err(e) => return reply_err(Some(id), &e),
            };
            match backend.cover(letter) {
                Ok(url) => reply_ok(id, json!({ "data_url": url })),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "list_albums" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type"]) {
                return reply_err(Some(id), &e);
            }
            match backend.albums() {
                Ok(list) => reply_ok(id, export_job::albums_json(&list)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "list_sound_profiles" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type"]) {
                return reply_err(Some(id), &e);
            }
            let (list, dir) = backend.sound_profiles();
            reply_ok(id, export_job::profiles_json(&list, &dir))
        }
        "plan_export" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "album", "profile", "bits"]) {
                return reply_err(Some(id), &e);
            }
            match export_choice(&object).and_then(|c| backend.plan_export(&c)) {
                Ok(plan) => reply_ok(id, export_job::plan_json(&plan)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "start_export" => {
            if let Err(e) = only_keys(
                &object,
                &["v", "id", "type", "album", "profile", "bits", "replace"],
            ) {
                return reply_err(Some(id), &e);
            }
            let Some(replace) = object.get("replace").and_then(Value::as_bool) else {
                return reply_err(Some(id), "replace must be true or false");
            };
            match export_choice(&object)
                .and_then(|c| backend.start_export(&c, replace, emit.clone()))
            {
                Ok(()) => reply_ok(id, json!({ "started": true })),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "open_folder" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "export"]) {
                return reply_err(Some(id), &e);
            }
            let export = match object.get("export") {
                None => false,
                Some(Value::Bool(b)) => *b,
                Some(_) => return reply_err(Some(id), "export must be true or false"),
            };
            match backend.open_folder(export) {
                Ok(path) => reply_ok(id, json!({ "opened": path })),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "get_profiles" | "rebuild_profiles" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type"]) {
                return reply_err(Some(id), &e);
            }
            let result = if kind == "get_profiles" {
                backend.profiles()
            } else {
                backend.rebuild_profiles()
            };
            match result {
                Ok(p) => reply_ok(id, profiles_json(&p)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "set_offset" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "key", "samples"]) {
                return reply_err(Some(id), &e);
            }
            let Some(key) = object.get("key").and_then(Value::as_str) else {
                return reply_err(Some(id), "set_offset needs the drive's key as text");
            };
            let samples = match object.get("samples") {
                Some(Value::Null) => None,
                Some(v) => match v.as_i64().and_then(|n| i32::try_from(n).ok()) {
                    Some(n) => Some(n),
                    None => {
                        return reply_err(Some(id), "samples must be a whole number or null");
                    }
                },
                None => {
                    return reply_err(
                        Some(id),
                        "set_offset needs samples: a whole number, or null for the drive's native alignment",
                    );
                }
            };
            match backend.set_drive_offset(key, samples) {
                Ok(p) => reply_ok(id, profiles_json(&p)),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        _ => reply_err(Some(id), "unknown request type"),
    }
}

// ---- the real drives ----

/// The real backend: Windows' optical drives through the same code the command line uses.
pub struct DriveBackend {
    store: SettingsStore,
    runner: JobRunner,
    /// What earlier rips on each drive measured, for the estimate.
    history: History,
    /// The profile of the optical drives (`drives.json`), built the first time the program runs.
    profile_store: ProfileStore,
    /// The folder of the last finished rip, for the "open folder" button.
    last_dir: Arc<Mutex<Option<PathBuf>>>,
    /// The same for the last finished export.
    last_export: Arc<Mutex<Option<PathBuf>>>,
    /// The dropped picture not yet kept. Holding it also orders everything that writes a cover.
    cover_pending: Mutex<Pending>,
}

fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    drive_characterization::format_utc(secs)
}

impl DriveBackend {
    /// The same, with the history of rips kept in this file.
    pub fn with_history(mut self, history: History) -> Self {
        self.history = history;
        self
    }

    /// The same, with the drive profile kept in this file.
    pub fn with_profile_store(mut self, store: ProfileStore) -> Self {
        self.profile_store = store;
        self
    }

    /// The read offset the person set for the drive with this letter, from its profile. A profile
    /// that cannot be read does not stop a rip: the native alignment is used.
    fn profile_offset(&self, letter: char) -> Option<i32> {
        let key = self.drive_key(letter)?;
        self.profile_store
            .load()
            .ok()
            .flatten()
            .and_then(|p| p.find(&key).and_then(|d| d.offset))
    }

    /// The drive's model and firmware as a history key, if it can be asked.
    fn drive_key(&self, letter: char) -> Option<String> {
        let transport = mmc_transport::SptiTransport::open(letter).ok()?;
        let (vendor, product, revision) = identity_of(&transport)?;
        Some(estimate::drive_key(&vendor, &product, &revision))
    }

    /// The speeds for this drive and where they came from. An unreadable history is not allowed to
    /// stop a rip: the typical figures are used and the reason is returned as a note.
    fn speeds_for(&self, key: Option<&str>) -> (estimate::Throughput, Basis, Option<String>) {
        match key.map(|k| self.history.throughput(k)) {
            Some(Ok((t, basis))) => (t, basis, None),
            Some(Err(e)) => (
                estimate::typical(),
                Basis::Typical,
                Some(format!(
                    "The history of earlier rips could not be used ({e})."
                )),
            ),
            None => (estimate::typical(), Basis::Typical, None),
        }
    }

    pub fn new(store: SettingsStore) -> Self {
        Self {
            store,
            runner: JobRunner::new(),
            history: History::standard(),
            profile_store: ProfileStore::standard(),
            last_dir: Arc::new(Mutex::new(None)),
            last_export: Arc::new(Mutex::new(None)),
            cover_pending: Mutex::default(),
        }
    }

    /// Every optical drive's profile, built now from what the drive reports about itself.
    fn probe_all(&self) -> Vec<profile::DriveProfile> {
        let now = now_utc();
        mmc_transport::optical_drive_letters()
            .into_iter()
            .map(|letter| profile::probe_drive(letter, &now))
            .collect()
    }

    /// Give each usable drive that is waiting for its disc check one, if a disc is in it now.
    fn check_discs(&self, profiles: &mut Profiles) {
        let letters = mmc_transport::optical_drive_letters();
        for d in &mut profiles.drives {
            let Some(letter) = d.last_letter.chars().next() else {
                continue;
            };
            if d.disc_check.status != "pending"
                || !d.usable
                || !letters.contains(&letter)
                || self.drive_key(letter).as_deref() != Some(d.key.as_str())
            {
                continue;
            }
            if let Ok(disc) = self.disc_of(letter) {
                d.disc_check = DiscCheck {
                    status: "toc_read".to_string(),
                    detail: format!(
                        "a disc was in the drive and its table of contents was read ({} audio \
                         track{})",
                        disc.audio_tracks.len(),
                        if disc.audio_tracks.len() == 1 {
                            ""
                        } else {
                            "s"
                        }
                    ),
                    checked_utc: Some(now_utc()),
                };
                // The check is a convenience: failing to record it must not break the window.
                let _ = self
                    .profile_store
                    .record_disc_check(&d.key, d.disc_check.clone());
            }
        }
    }

    /// The per-user settings file (`%APPDATA%\FlacRipper\settings.json`).
    pub fn standard() -> Self {
        Self::new(SettingsStore::standard())
    }

    /// Files were dropped on the window; the page asks about them with `stage_cover`.
    pub fn files_dropped(&self, paths: Vec<PathBuf>) {
        self.pending_cover().dropped(paths);
    }

    fn pending_cover(&self) -> std::sync::MutexGuard<'_, Pending> {
        // The data is a list of paths and bytes, still sound if a holder panicked.
        self.cover_pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Where the cover of the disc in this drive is kept, and its tag. Refused while a rip runs:
    /// the FLAC check compares the embedded picture with the file.
    fn cover_place(&self, letter: char) -> Result<(PathBuf, String), String> {
        if self.runner.is_running() {
            return Err(
                "a rip or an export is running: cancel it or wait for it first".to_string(),
            );
        }
        let settings = self.store.load()?;
        let tag = self.tag_of(letter)?;
        let out_dir = std::path::Path::new(&settings.out_dir);
        Ok((names::disc_dir(out_dir, &tag, None), tag))
    }

    /// Take a cover given before the names were chosen to the folder the names give the disc.
    fn follow_names(out_dir: &std::path::Path, tag: &str) -> Result<(), String> {
        crate::cover_store::move_to(
            &out_dir.join(metadata::unknown_album_folder(tag)),
            &names::disc_dir(out_dir, tag, None),
            tag,
        )
    }

    /// The tag of the disc in this drive (see `names::disc_tag`).
    /// The disc's tag, from its table of contents alone: a disc with a data track has no
    /// MusicBrainz ID here, and the cover, a dropped picture and the rip must still work for it.
    fn tag_of(&self, letter: char) -> Result<String, String> {
        Ok(names::disc_tag(&self.toc_of(letter)?))
    }

    fn toc_of(&self, letter: char) -> Result<drive_discovery::Toc, String> {
        let transport = mmc_transport::SptiTransport::open(letter)
            .map_err(|e| format!("cannot open drive {letter}: {e}"))?;
        let info = drive_discovery::probe_toc(&transport, &mmc_transport::CancelToken::new());
        info.toc
            .value
            .ok_or_else(|| format!("no table of contents: {}", info.toc.source))
    }

    fn disc_of(&self, letter: char) -> Result<crate::musicbrainz_cmd::Disc, String> {
        crate::musicbrainz_cmd::disc_from_toc(self.toc_of(letter)?).map_err(|e| e.to_string())
    }

    /// The disc for a release the person named: usable even when it has a data track, as that
    /// is the kind of disc whose own lookup cannot work.
    fn release_disc_of(&self, letter: char) -> Result<crate::musicbrainz_cmd::Disc, String> {
        crate::musicbrainz_cmd::disc_for_release(self.toc_of(letter)?).map_err(|e| e.to_string())
    }
}

fn identity_of(transport: &mmc_transport::SptiTransport) -> Option<(String, String, String)> {
    drive_discovery::read_inquiry(transport, &mmc_transport::CancelToken::new())
        .ok()
        .map(|i| (i.vendor, i.product, i.revision))
}

/// CTDB's candidates for the disc, from its saved answer or one request.
fn ask_ctdb(
    disc: &crate::musicbrainz_cmd::Disc,
    out_dir: &std::path::Path,
) -> Result<Vec<CandidateView>, String> {
    let tag = names::disc_tag(
        disc.toc
            .as_ref()
            .ok_or("the disc has no table of contents")?,
    );
    let found = names::ctdb_lookup(disc, &tag, out_dir, false, &mut |url| {
        let limits = ctdb_fetch::FetchLimits {
            timeout: std::time::Duration::from_secs(20),
            ..Default::default()
        };
        ctdb_fetch::fetch_lookup(url, &limits).map_err(|e| e.to_string())
    })?;
    Ok(found.iter().map(CandidateView::from).collect())
}

impl Backend for DriveBackend {
    fn cover(&self, letter: char) -> Result<Option<String>, String> {
        let settings = self.store.load()?;
        let tag = self.tag_of(letter)?;
        // The cover is kept in the disc's own folder, which the saved names decide.
        let folder = crate::names::disc_dir(std::path::Path::new(&settings.out_dir), &tag, None);
        Ok(crate::cover_view::cover_data_url(&folder, &tag))
    }

    fn eject(&self, letter: char) -> Result<(), String> {
        // Never while a rip runs: the disc being read must not be taken away.
        if self.runner.is_running() {
            return Err(
                "a rip or an export is running: cancel it or wait for it before ejecting"
                    .to_string(),
            );
        }
        mmc_transport::eject_media(letter).map_err(|e| e.to_string())
    }

    fn plan_cover(&self, letter: char) -> Result<CoverPlanView, String> {
        let settings = self.store.load()?;
        let out_dir = std::path::Path::new(&settings.out_dir);
        let tag = self.tag_of(letter)?;
        let folder = names::disc_dir(out_dir, &tag, None);
        if crate::cover_view::cover_data_url(&folder, &tag).is_some() {
            return Ok(CoverPlanView {
                requests: vec![],
                have_cover: true,
                notes: vec![
                    "A cover is already saved for this disc; no request is needed.".to_string(),
                ],
            });
        }
        if !names::album_path(out_dir, &tag).is_file() {
            return Ok(CoverPlanView {
                requests: vec![],
                have_cover: false,
                notes: vec![
                    "No names were chosen yet: the cover comes from the chosen MusicBrainz \
                     release, so choose names first."
                        .to_string(),
                ],
            });
        }
        if names_lack_release(&names::album_path(out_dir, &tag)) {
            return Ok(CoverPlanView {
                requests: vec![],
                have_cover: false,
                notes: vec![format!("No cover can be looked up: {NO_RELEASE}")],
            });
        }
        Ok(CoverPlanView {
            requests: vec![(
                COVER_REQUEST_HOST.to_string(),
                COVER_REQUEST_PURPOSE.to_string(),
            )],
            have_cover: false,
            notes: vec![],
        })
    }

    fn fetch_cover(&self, letter: char) -> Result<CoverFetchView, String> {
        use cover_art_fetch::{fetch_front, Limits};
        let settings = self.store.load()?;
        let contact = settings.effective_contact()?;
        let out_dir = std::path::Path::new(&settings.out_dir);
        let tag = self.tag_of(letter)?;
        let album = names::album_path(out_dir, &tag);
        if !album.is_file() {
            return Err(
                "No names were chosen yet: the cover comes from the chosen MusicBrainz release"
                    .to_string(),
            );
        }
        let folder = names::disc_dir(out_dir, &tag, Some(&album));
        // Held from the moment the answer is here until it is written, so a dropped picture is
        // either seen by the check after the answer or stored afterwards.
        let mut held = None;
        let got = auto_cmd::fetch_cover_file(
            &album,
            &folder,
            &tag,
            Some(contact.as_str().to_string()),
            false,
            &mut |url, c| {
                let answer = fetch_front(url, c, &Limits::default()).map_err(|e| e.to_string());
                held = Some(self.pending_cover());
                answer
            },
        );
        drop(held);
        let (state, detail) = match got.outcome {
            workflow::StepOutcome::Done { detail, .. } => ("saved", detail),
            workflow::StepOutcome::Skipped(why) if got.path.is_some() => ("already_saved", why),
            workflow::StepOutcome::Skipped(why) => ("none", why),
            workflow::StepOutcome::Failed(why) | workflow::StepOutcome::NeedsChoice(why) => {
                return Err(why)
            }
        };
        Ok(CoverFetchView {
            state,
            detail,
            data_url: crate::cover_view::cover_data_url(&folder, &tag),
        })
    }

    fn stage_cover(&self, letter: char) -> Result<StagedView, String> {
        let (folder, tag) = self.cover_place(letter)?;
        self.pending_cover().stage(&folder, &tag)
    }

    fn apply_cover(&self, letter: char, replace: bool) -> Result<Option<String>, String> {
        let (folder, tag) = self.cover_place(letter)?;
        self.pending_cover().apply(&folder, &tag, replace)?;
        Ok(crate::cover_view::cover_data_url(&folder, &tag))
    }

    fn discard_cover(&self) {
        self.pending_cover().discard();
    }

    fn remove_cover(&self, letter: char) -> Result<bool, String> {
        let (folder, tag) = self.cover_place(letter)?;
        let _held = self.pending_cover();
        crate::cover_store::remove(&folder, &tag)
    }

    fn plan_rip(&self, letter: char, cover: bool, subchannel: bool) -> Result<RipPlanView, String> {
        let settings = self.store.load()?;
        let toc = self.toc_of(letter)?;
        let tag = names::disc_tag(&toc);
        let key = self.drive_key(letter);
        let (speeds, basis, history_note) = self.speeds_for(key.as_deref());
        let est = estimate::estimate(&estimate::audio_ranges(&toc), subchannel, &speeds, basis);
        let album = names::album_path(std::path::Path::new(&settings.out_dir), &tag);
        let uses_names = album.is_file();
        let mut requests = Vec::new();
        let mut notes = Vec::new();
        if cover {
            let folder = names::disc_dir(std::path::Path::new(&settings.out_dir), &tag, None);
            let have_cover = auto_cmd::stored_cover(&folder, &tag).is_some();
            let (request, note) =
                rip_cover_plan(uses_names, names_lack_release(&album), have_cover);
            requests.extend(request);
            notes.extend(note);
        }
        if !uses_names {
            notes.push(
                "No names were chosen: the files get plain track numbers and no CUE sheet."
                    .to_string(),
            );
        }
        notes.extend(history_note);
        Ok(RipPlanView {
            estimate: Some(EstimateView::from_estimate(&est)),
            requests,
            uses_names,
            notes,
        })
    }

    fn start_job(&self, options: JobOptions, emit: Emit) -> Result<(), String> {
        let settings = self.store.load()?;
        let out_dir = PathBuf::from(&settings.out_dir);
        let toc = self.toc_of(options.drive)?;
        let tag = names::disc_tag(&toc);
        let tracks = estimate::audio_tracks(&toc);
        let ranges = estimate::audio_ranges(&toc);
        let key = self.drive_key(options.drive);
        let (speeds, basis, _) = self.speeds_for(key.as_deref());
        let pre = estimate::estimate(&ranges, options.subchannel, &speeds, basis);
        let live = LiveEta::new(&tracks, options.subchannel, pre, speeds);
        let album = names::album_path(&out_dir, &tag);
        let uses_names = album.is_file();
        // Only a disc with names can be asked about; a stored picture needs no names.
        let ask_cover = options.cover && uses_names;
        let contact = if ask_cover {
            Some(settings.effective_contact()?.as_str().to_string())
        } else {
            None
        };
        let args = AutoArgs {
            out: out_dir,
            overwrite: false,
            online: ask_cover,
            contact,
            metadata: uses_names.then_some(album),
            cd_text: false,
            pick: None,
            release: None,
            no_cover: !options.cover,
            no_subchannel: !options.subchannel,
            no_cue: !options.cue,
            dry_run: false,
            // The offset the person set for this drive in its profile; none means the drive's
            // native alignment. `auto` says whether a recorded measurement validates it.
            offset: self.profile_offset(options.drive),
            max_reads: 8,
            flac_level: options.flac_level,
            accuraterip_entry: None,
            ctdb_response: None,
            no_lookup: true,
            // The window keeps no .pcm files once every FLAC file passed its check.
            delete_pcm_when_done: true,
        };
        let drive = options.drive;
        let last_dir = self.last_dir.clone();
        let history = History::new(self.history.path().to_path_buf());
        self.runner.start(move |cancel| {
            let started = std::time::Instant::now();
            let clock: crate::live_eta::Clock = Arc::new(move || started.elapsed().as_secs_f64());
            let clock_for_activity = clock.clone();
            let tracker = EtaTracker::new(live, clock);
            let to_page = emit.clone();
            let page: EventSink = Arc::new(move |e: &Event| to_page(event_json(e)));
            let activity = crate::rip_activity::Activity::new(clock_for_activity);
            let sink: EventSink = activity.sink(throttled(tracker.sink(page)));
            let end = match auto_cmd::run_auto_with(drive, args, sink, &cancel, false) {
                Ok(out) => {
                    if let Some(dir) = out.summary_path.as_ref().and_then(|p| p.parent()) {
                        if let Ok(mut slot) = last_dir.lock() {
                            *slot = Some(dir.to_path_buf());
                        }
                    }
                    // Only a rip in which every track was read clean, first time, adds to the
                    // history: a cancelled, failed or retried rip says little about the drive.
                    let clean = out.summary.as_ref().is_some_and(|s| {
                        s.run_status == "completed"
                            && !s.tracks.is_empty()
                            && s.tracks.iter().all(|t| t.status == "secure")
                    });
                    if let (true, Some(key), Some(sample)) = (
                        clean,
                        key.as_deref(),
                        tracker.measured().and_then(|m| m.to_sample()),
                    ) {
                        if let Err(e) = history.record(key, sample) {
                            emit(event_json(&Event::Note(format!(
                                "The timing of this rip could not be saved ({e})."
                            ))));
                        }
                    }
                    end_json_with(&out, tracker.elapsed().round() as u32, &activity.timings())
                }
                Err(f) => stopped_json("failed", &f.to_string()),
            };
            emit(end);
        })
    }

    fn albums(&self) -> Result<AlbumList, String> {
        Ok(list_albums(std::path::Path::new(
            &self.store.load()?.out_dir,
        )))
    }

    fn sound_profiles(&self) -> (Vec<enhance::ListedProfile>, PathBuf) {
        let dir = enhance_cmd::profiles_dir();
        (enhance::list_profiles(&dir), dir)
    }

    fn plan_export(&self, choice: &ExportChoice) -> Result<ExportPlanView, String> {
        let out_dir = PathBuf::from(self.store.load()?.out_dir);
        export_job::plan(export_job::resolve(
            choice,
            &out_dir,
            &enhance_cmd::profiles_dir(),
            false,
        )?)
    }

    fn start_export(&self, choice: &ExportChoice, replace: bool, emit: Emit) -> Result<(), String> {
        let out_dir = PathBuf::from(self.store.load()?.out_dir);
        let request = export_job::resolve(choice, &out_dir, &enhance_cmd::profiles_dir(), replace)?;
        let last_export = self.last_export.clone();
        self.runner.start(move |cancel| {
            let (folder, end) = export_job::run(&request, &cancel, &|text| emit(text));
            // Noted before the page hears of the end and can ask to see the folder.
            if let (Some(folder), Ok(mut slot)) = (folder, last_export.lock()) {
                *slot = Some(folder);
            }
            emit(end);
        })
    }

    fn cancel_job(&self) -> bool {
        self.runner.cancel()
    }

    fn open_folder(&self, export: bool) -> Result<String, String> {
        let (slot, done) = if export {
            (&self.last_export, "exported")
        } else {
            (&self.last_dir, "ripped")
        };
        let dir = slot
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .ok_or_else(|| format!("nothing has been {done} in this session yet"))?;
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("cannot open {}: {e}", dir.display()))?;
        Ok(dir.display().to_string())
    }

    fn settings(&self) -> Result<Settings, String> {
        self.store.load()
    }

    fn set_settings(&self, update: Update) -> Result<Settings, String> {
        self.store.update(&update)
    }

    fn lookup_names(&self, letter: char) -> Result<NamesView, String> {
        let settings = self.store.load()?;
        let contact = settings.effective_contact()?;
        let disc = self.disc_of(letter)?;
        let out_dir = std::path::Path::new(&settings.out_dir);
        let tag = disc.toc.as_ref().map(names::disc_tag);
        let mut keep_names = false;
        let chain = lookup_chain(&ORDER, &mut |source| match source {
            Source::MusicBrainz => {
                let found = names::lookup(&disc, out_dir, &contact, &mut |url, c| {
                    names::unknown_disc_is_no_releases(musicbrainz_fetch::fetch_lookup(
                        url,
                        c,
                        &musicbrainz_fetch::FetchLimits::default(),
                    ))
                })?;
                if let (Some(tag), [only]) = (&tag, &found.candidates[..]) {
                    keep_names = names::has_other_names(out_dir, tag, only);
                }
                Ok(found.candidates.iter().map(CandidateView::from).collect())
            }
            Source::Ctdb => ask_ctdb(&disc, out_dir),
        });
        if chain.is_outage() {
            return Err(chain.reasons());
        }
        let notes = chain
            .misses
            .iter()
            .map(|(source, why)| format!("{}: {why}", source.label()))
            .collect();
        match chain.found {
            Some((_, candidates)) => Ok(NamesView {
                candidates,
                notes,
                keep_names,
            }),
            None => Ok(NamesView {
                candidates: Vec::new(),
                notes,
                keep_names,
            }),
        }
    }

    fn lookup_more(&self, letter: char, source: Source) -> Result<Vec<CandidateView>, String> {
        let settings = self.store.load()?;
        let disc = self.disc_of(letter)?;
        let out_dir = std::path::Path::new(&settings.out_dir);
        match source {
            Source::Ctdb => ask_ctdb(&disc, out_dir),
            Source::MusicBrainz => Err("MusicBrainz is asked by the disc lookup".to_string()),
        }
    }

    fn choose_names(
        &self,
        letter: char,
        source: Source,
        index: usize,
    ) -> Result<ChosenView, String> {
        let settings = self.store.load()?;
        let disc = self.disc_of(letter)?;
        let tag = names::disc_tag(
            disc.toc
                .as_ref()
                .ok_or("the disc has no table of contents")?,
        );
        let out_dir = std::path::Path::new(&settings.out_dir);
        let (path, c) = match source {
            Source::MusicBrainz => names::choose(&disc, &tag, out_dir, index)?,
            Source::Ctdb => names::choose_ctdb(&disc, &tag, out_dir, index, false)?,
        };
        Self::follow_names(std::path::Path::new(&settings.out_dir), &tag)?;
        Ok(ChosenView {
            album_path: path.display().to_string(),
            title: c.title,
            artist: c.artist,
            date: c.date,
            tracks: c.tracks.into_iter().map(|t| (t.number, t.title)).collect(),
        })
    }
    fn search_names(&self, letter: char, text: &str) -> Result<Vec<CandidateView>, String> {
        let settings = self.store.load()?;
        let contact = settings.effective_contact()?;
        let disc = self.disc_of(letter)?;
        let tag = names::disc_tag(
            disc.toc
                .as_ref()
                .ok_or("the disc has no table of contents")?,
        );
        let hits = names::search(
            &disc,
            &tag,
            std::path::Path::new(&settings.out_dir),
            text,
            &contact,
            &mut |url, c| {
                musicbrainz_fetch::fetch_release(url, c, &musicbrainz_fetch::FetchLimits::default())
                    .map_err(|e| e.to_string())
            },
        )?;
        Ok(hits.iter().map(CandidateView::from).collect())
    }

    fn choose_found(&self, letter: char, index: usize) -> Result<ChosenView, String> {
        let settings = self.store.load()?;
        let contact = settings.effective_contact()?;
        let disc = self.disc_of(letter)?;
        let tag = names::disc_tag(
            disc.toc
                .as_ref()
                .ok_or("the disc has no table of contents")?,
        );
        let (path, c) = names::choose_found(
            &disc,
            &tag,
            std::path::Path::new(&settings.out_dir),
            index,
            &contact,
            &mut |url, c| {
                musicbrainz_fetch::fetch_release(url, c, &musicbrainz_fetch::FetchLimits::default())
                    .map_err(|e| e.to_string())
            },
        )?;
        Self::follow_names(std::path::Path::new(&settings.out_dir), &tag)?;
        Ok(ChosenView {
            album_path: path.display().to_string(),
            title: c.title,
            artist: c.artist,
            date: c.date,
            tracks: c.tracks.into_iter().map(|t| (t.number, t.title)).collect(),
        })
    }

    fn lookup_release(&self, letter: char, text: &str) -> Result<CandidateView, String> {
        let release_id = musicbrainz::release_id_from_address(text).map_err(|e| e.to_string())?;
        let settings = self.store.load()?;
        let contact = settings.effective_contact()?;
        let disc = self.release_disc_of(letter)?;
        let found = names::lookup_release(
            &disc,
            std::path::Path::new(&settings.out_dir),
            &release_id,
            &contact,
            &mut |url, c| {
                musicbrainz_fetch::fetch_release(url, c, &musicbrainz_fetch::FetchLimits::default())
                    .map_err(names::release_fetch_error)
            },
        )?;
        Ok(CandidateView {
            from: format!("{} (by address)", Source::MusicBrainz.label()),
            ..CandidateView::from(&found)
        })
    }

    fn choose_release(&self, letter: char, release_id: &str) -> Result<ChosenView, String> {
        let settings = self.store.load()?;
        let disc = self.release_disc_of(letter)?;
        let tag = names::disc_tag(
            disc.toc
                .as_ref()
                .ok_or("the disc has no table of contents")?,
        );
        let out_dir = std::path::Path::new(&settings.out_dir);
        let (path, c) = names::choose_release(&disc, &tag, out_dir, release_id)?;
        Self::follow_names(out_dir, &tag)?;
        Ok(ChosenView {
            album_path: path.display().to_string(),
            title: c.title,
            artist: c.artist,
            date: c.date,
            tracks: c.tracks.into_iter().map(|t| (t.number, t.title)).collect(),
        })
    }

    fn list_drives(&self) -> Vec<DriveView> {
        mmc_transport::optical_drive_letters()
            .into_iter()
            .map(|letter| {
                let identity = mmc_transport::SptiTransport::open(letter)
                    .ok()
                    .and_then(|t| identity_of(&t));
                let (vendor, product, revision) = identity.unwrap_or_default();
                DriveView {
                    letter,
                    vendor,
                    product,
                    revision,
                }
            })
            .collect()
    }

    fn read_disc(&self, letter: char) -> Result<DiscView, String> {
        let transport = mmc_transport::SptiTransport::open(letter)
            .map_err(|e| format!("cannot open drive {letter}: {e}"))?;
        let identity = identity_of(&transport);
        let info = drive_discovery::probe_toc(&transport, &mmc_transport::CancelToken::new());
        let toc = info
            .toc
            .value
            .ok_or_else(|| format!("no table of contents: {}", info.toc.source))?;
        let (_, _, note) =
            crate::auto_cmd::resolve_offset(self.profile_offset(letter), identity.as_ref());
        Ok(DiscView::from_toc(&toc, note))
    }

    fn profiles(&self) -> Result<Profiles, String> {
        let mut profiles = match self.profile_store.load()? {
            // The first run: nothing is saved, so build the profile of every drive now.
            None => {
                let built = profile::merge(None, self.probe_all());
                self.profile_store.save(&built)?;
                built
            }
            Some(saved) => {
                // A drive that is new since the profile was made gets its own profile; a drive
                // that changed its letter keeps its profile and the new letter.
                let now = now_utc();
                let mut fresh = Vec::new();
                let mut moved: Vec<(String, char)> = Vec::new();
                for letter in mmc_transport::optical_drive_letters() {
                    if let Some(key) = self.drive_key(letter) {
                        match saved.find(&key) {
                            Some(d) if d.last_letter != letter.to_string() => {
                                moved.push((key, letter));
                            }
                            Some(_) => {}
                            None => fresh.push(profile::probe_drive(letter, &now)),
                        }
                    }
                }
                if fresh.is_empty() && moved.is_empty() {
                    saved
                } else {
                    let mut merged = profile::merge(Some(&saved), fresh);
                    for (key, letter) in moved {
                        if let Some(d) = merged.drives.iter_mut().find(|d| d.key == key) {
                            d.last_letter = letter.to_string();
                        }
                    }
                    self.profile_store.save(&merged)?;
                    merged
                }
            }
        };
        self.check_discs(&mut profiles);
        Ok(profiles)
    }

    fn rebuild_profiles(&self) -> Result<Profiles, String> {
        let old = self.profile_store.load()?;
        let rebuilt = profile::merge(old.as_ref(), self.probe_all());
        self.profile_store.save(&rebuilt)?;
        let mut profiles = rebuilt;
        self.check_discs(&mut profiles);
        Ok(profiles)
    }

    fn set_drive_offset(&self, key: &str, samples: Option<i32>) -> Result<Profiles, String> {
        // The profile is made on the first start; if it is somehow missing, make it first.
        if self.profile_store.load()?.is_none() {
            self.profiles()?;
        }
        self.profile_store.set_offset(key, samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::{Cell, RefCell};

    struct Fake {
        lookups: Cell<u32>,
        more: Cell<Option<Source>>,
        chosen_from: Cell<Option<Source>>,
        chosen: Cell<Option<usize>>,
        /// The texts searched for (each would be one request) and the result chosen from one.
        searches: RefCell<Vec<String>>,
        found_chosen: Cell<Option<usize>>,
        release_lookups: RefCell<Vec<String>>,
        release_chosen: RefCell<Vec<String>>,
        settings: RefCell<Settings>,
        started: RefCell<Vec<JobOptions>>,
        /// The exports planned (no `replace`) and started.
        exports: RefCell<Vec<(ExportChoice, Option<bool>)>>,
        cancels: Cell<u32>,
        cover: RefCell<Option<String>>,
        profiles: RefCell<Profiles>,
        /// How many times the profile was asked for, and how many times it was rebuilt.
        profile_asks: Cell<u32>,
        rebuilds: Cell<u32>,
        /// How many cover lookups were made (each would be one request).
        cover_fetches: Cell<u32>,
        /// The drives asked to open their tray.
        ejects: RefCell<Vec<char>>,
    }

    fn fake_profile(
        vendor: &str,
        product: &str,
        revision: &str,
        letter: char,
    ) -> profile::DriveProfile {
        profile::build(profile::Facts {
            letter,
            identity: Some((vendor.into(), product.into(), revision.into())),
            optical: true,
            open_error: None,
            advertised: profile::Advertised {
                cd_da_commands: Some(true),
                c2_pointers: Some(true),
                stream_accurate: Some(false),
                cd_text: Some(true),
                profiles: vec!["CD-ROM".into()],
            },
            now_utc: "2026-11-06T20:00:00Z".into(),
        })
    }

    impl Fake {
        fn new() -> Fake {
            Fake {
                profile_asks: Cell::new(0),
                rebuilds: Cell::new(0),
                cover_fetches: Cell::new(0),
                ejects: RefCell::new(Vec::new()),
                profiles: RefCell::new(Profiles {
                    schema_version: profile::PROFILE_SCHEMA.into(),
                    drives: vec![
                        fake_profile("ACME", "CD 9000", "1.0", 'G'),
                        fake_profile("hp HLDS", "DVDROM DUD1N", "MDM2", 'H'),
                    ],
                }),
                lookups: Cell::new(0),
                more: Cell::new(None),
                chosen_from: Cell::new(None),
                chosen: Cell::new(None),
                searches: RefCell::new(Vec::new()),
                found_chosen: Cell::new(None),
                release_lookups: RefCell::new(Vec::new()),
                release_chosen: RefCell::new(Vec::new()),
                started: RefCell::new(Vec::new()),
                exports: RefCell::new(Vec::new()),
                cancels: Cell::new(0),
                cover: RefCell::new(None),
                settings: RefCell::new(Settings {
                    out_dir: "C:\\Music".into(),
                    contact: None,
                }),
            }
        }
    }

    impl Backend for Fake {
        fn eject(&self, letter: char) -> Result<(), String> {
            self.ejects.borrow_mut().push(letter);
            Ok(())
        }
        fn plan_cover(&self, _letter: char) -> Result<CoverPlanView, String> {
            let have = self.cover.borrow().is_some();
            Ok(CoverPlanView {
                requests: if have {
                    vec![]
                } else {
                    vec![("coverartarchive.org".into(), "one cover lookup".into())]
                },
                have_cover: have,
                notes: vec![],
            })
        }
        fn fetch_cover(&self, _letter: char) -> Result<CoverFetchView, String> {
            self.cover_fetches.set(self.cover_fetches.get() + 1);
            *self.cover.borrow_mut() = Some("data:image/png;base64,AAAA".to_string());
            Ok(CoverFetchView {
                state: "saved",
                detail: "saved cover.jpg".into(),
                data_url: self.cover.borrow().clone(),
            })
        }
        fn stage_cover(&self, _letter: char) -> Result<StagedView, String> {
            Ok(StagedView {
                data_url: "data:image/png;base64,NEW".to_string(),
                media_type: "image/png".to_string(),
                width: 300,
                height: 200,
                bytes: 45,
                has_current: self.cover.borrow().is_some(),
                current: self.cover.borrow().clone(),
            })
        }
        fn apply_cover(&self, _letter: char, replace: bool) -> Result<Option<String>, String> {
            if self.cover.borrow().is_some() && !replace {
                return Err("this disc already has a cover".to_string());
            }
            *self.cover.borrow_mut() = Some("data:image/png;base64,NEW".to_string());
            Ok(self.cover.borrow().clone())
        }
        fn discard_cover(&self) {}
        fn remove_cover(&self, _letter: char) -> Result<bool, String> {
            Ok(self.cover.borrow_mut().take().is_some())
        }
        fn cover(&self, letter: char) -> Result<Option<String>, String> {
            Ok(if letter == 'G' {
                self.cover.borrow().clone()
            } else {
                None
            })
        }
        fn plan_rip(
            &self,
            _letter: char,
            cover: bool,
            subchannel: bool,
        ) -> Result<RipPlanView, String> {
            Ok(RipPlanView {
                estimate: Some(EstimateView {
                    sectors: 217_307,
                    read_seconds: 977,
                    encode_seconds: 51,
                    scan_seconds: if subchannel { 8 } else { 0 },
                    total_seconds: if subchannel { 1036 } else { 1028 },
                    basis_kind: "history",
                    basis_samples: Some(3),
                    basis_words: "based on this drive's last 3 rips".into(),
                }),
                requests: if cover {
                    vec![("coverartarchive.org".into(), "one cover lookup".into())]
                } else {
                    vec![]
                },
                uses_names: true,
                notes: vec![],
            })
        }
        fn start_job(&self, options: JobOptions, emit: Emit) -> Result<(), String> {
            if !self.started.borrow().is_empty() {
                return Err("a rip is already running".into());
            }
            self.started.borrow_mut().push(options);
            emit(r#"{"v":1,"event":"note","text":"started"}"#.to_string());
            Ok(())
        }
        fn cancel_job(&self) -> bool {
            self.cancels.set(self.cancels.get() + 1);
            !self.started.borrow().is_empty()
        }
        fn albums(&self) -> Result<AlbumList, String> {
            Ok(AlbumList::default())
        }
        fn sound_profiles(&self) -> (Vec<enhance::ListedProfile>, PathBuf) {
            let none = PathBuf::from("C:\\none");
            (enhance::list_profiles(&none), none)
        }
        fn plan_export(&self, choice: &ExportChoice) -> Result<ExportPlanView, String> {
            self.exports.borrow_mut().push((choice.clone(), None));
            Ok(ExportPlanView {
                destination: "C:\\Music\\Enhanced\\A [warm]".into(),
                tracks: 3,
                replaces: true,
                missing_tracks: vec![2],
            })
        }
        fn start_export(
            &self,
            choice: &ExportChoice,
            replace: bool,
            _emit: Emit,
        ) -> Result<(), String> {
            self.exports
                .borrow_mut()
                .push((choice.clone(), Some(replace)));
            Ok(())
        }
        fn open_folder(&self, export: bool) -> Result<String, String> {
            if export {
                return Ok("C:\\Music\\Enhanced".into());
            }
            Err("nothing has been ripped in this session yet".into())
        }
        fn settings(&self) -> Result<Settings, String> {
            Ok(self.settings.borrow().clone())
        }
        fn set_settings(&self, update: Update) -> Result<Settings, String> {
            if update.out_dir.as_deref() == Some("bad") {
                return Err("the output folder must be a full path".into());
            }
            let mut s = self.settings.borrow_mut();
            if let Some(d) = update.out_dir {
                s.out_dir = d;
            }
            if let Some(c) = update.contact {
                s.contact = (!c.is_empty()).then_some(c);
            }
            Ok(s.clone())
        }
        fn lookup_more(&self, _letter: char, source: Source) -> Result<Vec<CandidateView>, String> {
            self.more.set(Some(source));
            Ok(vec![])
        }
        fn lookup_names(&self, _letter: char) -> Result<NamesView, String> {
            self.lookups.set(self.lookups.get() + 1);
            Ok(NamesView {
                keep_names: false,
                notes: vec![],
                candidates: vec![CandidateView {
                    index: 1,
                    source: Source::MusicBrainz,
                    from: "MusicBrainz".into(),
                    approximate: false,
                    release_id: Some("r1".into()),
                    title: "Album".into(),
                    artist: "Band".into(),
                    date: Some("1985".into()),
                    country: None,
                    barcode: None,
                    labels: vec![],
                    format: Some("CD".into()),
                    disc: 1,
                    disc_total: 1,
                    track_count: 3,
                }],
            })
        }
        fn choose_names(
            &self,
            _letter: char,
            source: Source,
            index: usize,
        ) -> Result<ChosenView, String> {
            self.chosen.set(Some(index));
            self.chosen_from.set(Some(source));
            Ok(ChosenView {
                album_path: "C:\\Music\\album.json".into(),
                title: "Album".into(),
                artist: "Band".into(),
                date: None,
                tracks: vec![(1, "One".into())],
            })
        }
        fn search_names(&self, _letter: char, text: &str) -> Result<Vec<CandidateView>, String> {
            self.searches.borrow_mut().push(text.to_string());
            Ok(vec![CandidateView {
                index: 1,
                source: Source::MusicBrainz,
                from: "MusicBrainz".into(),
                approximate: true,
                release_id: Some("r9".into()),
                title: "Found".into(),
                artist: "Band".into(),
                date: None,
                country: None,
                barcode: None,
                labels: vec![],
                format: Some("CD".into()),
                disc: 1,
                disc_total: 1,
                track_count: 3,
            }])
        }
        fn choose_found(&self, _letter: char, index: usize) -> Result<ChosenView, String> {
            self.found_chosen.set(Some(index));
            Ok(ChosenView {
                album_path: "C:\\Music\\album.json".into(),
                title: "Found".into(),
                artist: "Band".into(),
                date: None,
                tracks: vec![(1, "One".into())],
            })
        }
        fn lookup_release(&self, _letter: char, text: &str) -> Result<CandidateView, String> {
            self.release_lookups.borrow_mut().push(text.to_string());
            Ok(CandidateView {
                index: 1,
                source: Source::MusicBrainz,
                from: "MusicBrainz (by address)".into(),
                approximate: true,
                release_id: Some("a0bb2d20-1b46-490f-8a17-d823603fa36a".into()),
                title: "Pasted".into(),
                artist: "Band".into(),
                date: None,
                country: None,
                barcode: None,
                labels: vec![],
                format: None,
                disc: 1,
                disc_total: 1,
                track_count: 3,
            })
        }
        fn choose_release(&self, _letter: char, release_id: &str) -> Result<ChosenView, String> {
            self.release_chosen
                .borrow_mut()
                .push(release_id.to_string());
            Ok(ChosenView {
                album_path: "C:\\Music\\album.json".into(),
                title: "Pasted".into(),
                artist: "Band".into(),
                date: None,
                tracks: vec![(1, "One".into())],
            })
        }
        fn profiles(&self) -> Result<Profiles, String> {
            self.profile_asks.set(self.profile_asks.get() + 1);
            Ok(self.profiles.borrow().clone())
        }
        fn rebuild_profiles(&self) -> Result<Profiles, String> {
            self.rebuilds.set(self.rebuilds.get() + 1);
            Ok(self.profiles.borrow().clone())
        }
        fn set_drive_offset(&self, key: &str, samples: Option<i32>) -> Result<Profiles, String> {
            if samples.is_some_and(|n| n.abs() > profile::MAX_OFFSET_SAMPLES) {
                return Err("an offset of that size is out of range".into());
            }
            let mut p = self.profiles.borrow_mut();
            let d = p
                .drives
                .iter_mut()
                .find(|d| d.key == key)
                .ok_or_else(|| format!("no drive {key:?} in the profile"))?;
            d.offset = samples;
            Ok(p.clone())
        }
        fn list_drives(&self) -> Vec<DriveView> {
            vec![DriveView {
                letter: 'G',
                vendor: "ACME".into(),
                product: "CD 9000".into(),
                revision: "1.0".into(),
            }]
        }
        fn read_disc(&self, letter: char) -> Result<DiscView, String> {
            if letter == 'G' {
                Ok(DiscView {
                    state: "audio",
                    tracks: vec![TrackView {
                        number: 1,
                        is_audio: true,
                        start_lba: 0,
                        length_sectors: Some(1000),
                    }],
                    leadout_lba: Some(1000),
                    offset_note: "none".into(),
                })
            } else {
                Err("no disc in the drive".into())
            }
        }
    }

    fn reply(text: &str) -> Value {
        reply_with(&Fake::new(), text)
    }

    fn reply_with(fake: &Fake, text: &str) -> Value {
        serde_json::from_str(&handle(fake, text)).expect("a reply is always JSON")
    }

    fn dud1n_key() -> String {
        estimate::drive_key("hp HLDS", "DVDROM DUD1N", "MDM2")
    }

    #[test]
    fn get_profiles_returns_every_drive_with_what_it_advertised_and_no_extra_facts() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":3,"type":"get_profiles"}"#);
        assert_eq!(r["ok"], true, "{r}");
        let drives = r["result"]["drives"].as_array().unwrap();
        assert_eq!(drives.len(), 2);
        let d = &drives[0];
        assert_eq!(d["vendor"], "ACME");
        assert_eq!(d["letter"], "G");
        assert_eq!(d["usable"], true);
        assert_eq!(d["reasons"].as_array().unwrap().len(), 0);
        assert_eq!(d["advertised"]["cd_da_commands"], true);
        assert_eq!(d["advertised"]["stream_accurate"], false);
        assert_eq!(d["disc_check"]["status"], "pending");
        assert_eq!(d["offset"], Value::Null);
        assert_eq!(d["offset_validated"], false);
        assert!(d["offset_note"]
            .as_str()
            .unwrap()
            .contains("native alignment"));
        assert_eq!(fake.profile_asks.get(), 1);
        assert_eq!(fake.rebuilds.get(), 0, "asking must not rebuild");
    }

    #[test]
    fn rebuild_profiles_asks_the_engine_to_rebuild() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":3,"type":"rebuild_profiles"}"#);
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(fake.rebuilds.get(), 1);
    }

    #[test]
    fn an_offset_is_set_and_cleared_and_the_reply_says_whether_a_measurement_validates_it() {
        let fake = Fake::new();
        let key = dud1n_key();
        let set = |samples: &str| {
            reply_with(
                &fake,
                &format!(
                    r#"{{"v":1,"id":4,"type":"set_offset","key":"{key}","samples":{samples}}}"#
                ),
            )
        };
        let r = set("6");
        assert_eq!(r["ok"], true, "{r}");
        let d = &r["result"]["drives"][1];
        assert_eq!(d["offset"], 6);
        assert_eq!(
            d["offset_validated"], true,
            "the DUD1N's +6 has a recorded measurement"
        );
        let r = set("3");
        assert_eq!(r["result"]["drives"][1]["offset"], 3);
        assert_eq!(r["result"]["drives"][1]["offset_validated"], false);
        assert!(r["result"]["drives"][1]["offset_note"]
            .as_str()
            .unwrap()
            .contains("not validated"));
        let r = set("null");
        assert_eq!(r["result"]["drives"][1]["offset"], Value::Null);
    }

    #[test]
    fn a_bad_offset_request_is_refused_and_changes_nothing() {
        let fake = Fake::new();
        let key = dud1n_key();
        for text in [
            format!(r#"{{"v":1,"id":4,"type":"set_offset","key":"{key}"}}"#),
            format!(r#"{{"v":1,"id":4,"type":"set_offset","key":"{key}","samples":1.5}}"#),
            format!(r#"{{"v":1,"id":4,"type":"set_offset","key":"{key}","samples":"6"}}"#),
            format!(r#"{{"v":1,"id":4,"type":"set_offset","key":"{key}","samples":99999999999}}"#),
            format!(r#"{{"v":1,"id":4,"type":"set_offset","key":"{key}","samples":6,"extra":1}}"#),
            r#"{"v":1,"id":4,"type":"set_offset","samples":6}"#.to_string(),
            r#"{"v":1,"id":4,"type":"set_offset","key":7,"samples":6}"#.to_string(),
            format!(r#"{{"v":1,"id":4,"type":"set_offset","key":"{key}","samples":99999}}"#),
            r#"{"v":1,"id":4,"type":"set_offset","key":"no such drive","samples":6}"#.to_string(),
            r#"{"v":1,"id":4,"type":"get_profiles","extra":1}"#.to_string(),
        ] {
            assert_eq!(reply_with(&fake, &text)["ok"], false, "{text}");
        }
        assert!(fake
            .profiles
            .borrow()
            .drives
            .iter()
            .all(|d| d.offset.is_none()));
    }

    #[test]
    fn list_drives_returns_the_drives_and_echoes_the_id() {
        let r = reply(r#"{"v":1,"id":7,"type":"list_drives"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["id"], 7);
        assert_eq!(r["v"], 1);
        assert_eq!(r["result"]["drives"][0]["letter"], "G");
        assert_eq!(r["result"]["drives"][0]["product"], "CD 9000");
    }

    #[test]
    fn read_disc_returns_the_tracks_or_the_reason() {
        let r = reply(r#"{"v":1,"id":2,"type":"read_disc","drive":"g"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["result"]["state"], "audio");
        assert_eq!(r["result"]["tracks"][0]["length_sectors"], 1000);
        assert_eq!(r["result"]["leadout_lba"], 1000);

        let r = reply(r#"{"v":1,"id":3,"type":"read_disc","drive":"H"}"#);
        assert_eq!(r["ok"], false);
        assert_eq!(r["error"], "no disc in the drive");
        assert_eq!(r["id"], 3);
    }

    #[test]
    fn bad_requests_get_an_error_reply_and_never_reach_the_backend() {
        let bad = [
            "",
            "nonsense",
            "[]",
            "42",
            r#"{"v":1,"type":"list_drives"}"#,
            r#"{"v":1,"id":"1","type":"list_drives"}"#,
            r#"{"v":2,"id":1,"type":"list_drives"}"#,
            r#"{"id":1,"type":"list_drives"}"#,
            r#"{"v":1,"id":1}"#,
            r#"{"v":1,"id":1,"type":"eject"}"#,
            r#"{"v":1,"id":1,"type":"list_drives","drive":"G"}"#,
            r#"{"v":1,"id":1,"type":"list_drives","extra":true}"#,
            r#"{"v":1,"id":1,"type":"read_disc"}"#,
            r#"{"v":1,"id":1,"type":"read_disc","drive":"GG"}"#,
            r#"{"v":1,"id":1,"type":"read_disc","drive":"G:"}"#,
            r#"{"v":1,"id":1,"type":"read_disc","drive":7}"#,
            r#"{"v":1,"id":1,"type":"read_disc","drive":"1"}"#,
            r#"{"v":1,"id":1,"type":"read_disc","drive":"G","confirmed":true}"#,
        ];
        for text in bad {
            let r = reply(text);
            assert_eq!(r["ok"], false, "{text:?} was accepted: {r}");
            assert!(r["error"].as_str().is_some_and(|e| !e.is_empty()), "{text}");
        }
    }

    #[test]
    fn an_oversized_request_is_refused_unread() {
        let big = format!(
            r#"{{"v":1,"id":1,"type":"list_drives","pad":"{}"}}"#,
            "x".repeat(MAX_REQUEST_BYTES)
        );
        let r = reply(&big);
        assert_eq!(r["ok"], false);
        assert_eq!(r["error"], "the request is too large");
    }

    #[test]
    fn the_disc_state_follows_the_table_of_contents() {
        use drive_discovery::parse_toc;
        let toc = |tracks: &[(u8, u8, u32)]| {
            let len = 2 + 8 * (tracks.len() + 1);
            let mut out = vec![
                (len >> 8) as u8,
                len as u8,
                tracks[0].0,
                tracks.last().unwrap().0,
            ];
            for &(number, control, lba) in tracks {
                out.extend([0, 0x10 | control, number, 0]);
                out.extend(lba.to_be_bytes());
            }
            out.extend([0, 0x10, 0xAA, 0]);
            out.extend(9000u32.to_be_bytes());
            parse_toc(&out).unwrap()
        };
        let state = |t: &Toc| DiscView::from_toc(t, String::new()).state;
        assert_eq!(state(&toc(&[(1, 0, 0), (2, 0, 3000)])), "audio");
        assert_eq!(state(&toc(&[(1, 0, 0), (2, 4, 3000)])), "mixed");
        assert_eq!(state(&toc(&[(1, 4, 0)])), "data");
        let d = DiscView::from_toc(&toc(&[(1, 0, 0), (2, 0, 3000)]), "note".into());
        assert_eq!(d.tracks.len(), 2);
        assert_eq!(d.tracks[0].length_sectors, Some(3000));
        assert_eq!(d.leadout_lba, Some(9000));
    }

    // ---- settings and names ----

    #[test]
    fn settings_are_read_and_changed_through_the_protocol() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":1,"type":"get_settings"}"#);
        assert_eq!(r["result"]["out_dir"], "C:\\Music");
        assert_eq!(r["result"]["contact"], Value::Null);
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"set_settings","contact":"Me, https://example.org"}"#,
        );
        assert_eq!(r["ok"], true);
        assert_eq!(r["result"]["contact"], "Me, https://example.org");
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":3,"type":"set_settings","contact":""}"#,
        );
        assert_eq!(r["result"]["contact"], Value::Null);
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":4,"type":"set_settings","out_dir":"bad"}"#,
        );
        assert_eq!(r["ok"], false);
    }

    #[test]
    fn bad_settings_requests_are_refused() {
        for text in [
            r#"{"v":1,"id":1,"type":"set_settings","out_dir":5}"#,
            r#"{"v":1,"id":1,"type":"set_settings","contact":null}"#,
            r#"{"v":1,"id":1,"type":"set_settings","extra":1}"#,
            r#"{"v":1,"id":1,"type":"get_settings","out_dir":"C:\\x"}"#,
        ] {
            assert_eq!(reply(text)["ok"], false, "{text}");
        }
    }

    #[test]
    fn the_plan_lists_both_sources_and_sends_nothing() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":1,"type":"plan_lookup","drive":"G"}"#);
        assert_eq!(r["ok"], true);
        let requests = r["result"]["requests"].as_array().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["host"], "musicbrainz.org");
        assert_eq!(requests[1]["host"], "db.cue.tools");
        assert_eq!(
            r["result"]["contact_set"], true,
            "a contact is always available: the built-in project page"
        );
        assert!(
            !r.to_string().contains("github.com"),
            "the plan names the kind of contact, not the address"
        );
        assert_eq!(fake.lookups.get(), 0, "planning must not look anything up");
        fake.set_settings(Update {
            out_dir: None,
            contact: Some("Me, https://example.org".into()),
        })
        .unwrap();
        let r = reply_with(&fake, r#"{"v":1,"id":2,"type":"plan_lookup","drive":"G"}"#);
        assert_eq!(r["result"]["contact_set"], true);
        assert!(
            !r.to_string().contains("example.org"),
            "the plan must not show the contact"
        );
    }

    #[test]
    fn names_without_a_release_are_told_apart_from_names_with_one() {
        let dir = std::env::temp_dir().join(format!("flacripper-release-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("album.json");
        let album = |extra: &str| {
            format!(
                r#"{{"title":"T","artist":"A",{extra}"tracks":[{{"number":1,"title":"One"}}]}}"#
            )
        };
        std::fs::write(&path, album("")).unwrap();
        assert!(names_lack_release(&path));
        std::fs::write(
            &path,
            album(r#""musicbrainz_release_id":"ad96923b-54ba-353a-9c22-7703743dbfaf","#),
        )
        .unwrap();
        assert!(!names_lack_release(&path));
        std::fs::write(&path, "not json").unwrap();
        assert!(
            !names_lack_release(&path),
            "an unreadable file is not judged here"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_choice_names_its_source_and_defaults_to_musicbrainz() {
        let fake = Fake::new();
        reply_with(
            &fake,
            r#"{"v":1,"id":1,"type":"choose_names","drive":"G","index":2}"#,
        );
        assert_eq!(fake.chosen_from.get(), Some(Source::MusicBrainz));
        reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"choose_names","drive":"G","index":1,"source":"ctdb"}"#,
        );
        assert_eq!(fake.chosen_from.get(), Some(Source::Ctdb));
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":3,"type":"choose_names","drive":"G","index":1,"source":"x"}"#,
        );
        assert_eq!(r["ok"], false, "{r}");
    }

    #[test]
    fn another_source_is_asked_only_when_confirmed() {
        let fake = Fake::new();
        for line in [
            r#"{"v":1,"id":1,"type":"lookup_more","drive":"G","source":"ctdb"}"#,
            r#"{"v":1,"id":1,"type":"lookup_more","drive":"G","source":"musicbrainz","confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"lookup_more","drive":"G","confirmed":true}"#,
        ] {
            let r = reply_with(&fake, line);
            assert_eq!(r["ok"], false, "{r}");
        }
        assert_eq!(fake.more.get(), None);
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"lookup_more","drive":"G","source":"ctdb","confirmed":true}"#,
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(fake.more.get(), Some(Source::Ctdb));
    }

    #[test]
    fn a_lookup_is_refused_unless_it_says_confirmed_true() {
        let fake = Fake::new();
        fake.set_settings(Update {
            out_dir: None,
            contact: Some("Me, https://example.org".into()),
        })
        .unwrap();
        for text in [
            r#"{"v":1,"id":1,"type":"lookup","drive":"G"}"#,
            r#"{"v":1,"id":1,"type":"lookup","drive":"G","confirmed":false}"#,
            r#"{"v":1,"id":1,"type":"lookup","drive":"G","confirmed":"true"}"#,
            r#"{"v":1,"id":1,"type":"lookup","drive":"G","confirmed":1}"#,
            r#"{"v":1,"id":1,"type":"lookup","drive":"G","confirmed":null}"#,
        ] {
            let r = reply_with(&fake, text);
            assert_eq!(r["ok"], false, "{text}");
            assert!(r["error"].as_str().unwrap().contains("confirmed:true"));
        }
        assert_eq!(
            fake.lookups.get(),
            0,
            "nothing may be asked without confirmation"
        );

        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"lookup","drive":"g","confirmed":true}"#,
        );
        assert_eq!(r["ok"], true);
        assert_eq!(fake.lookups.get(), 1);
        assert_eq!(r["result"]["candidates"][0]["title"], "Album");
        assert_eq!(r["result"]["candidates"][0]["track_count"], 3);
        assert!(
            !r.to_string().contains("example.org"),
            "the reply shows the contact"
        );
    }

    #[test]
    fn a_confirmed_lookup_needs_no_contact_to_be_set_by_the_person() {
        let r = reply(r#"{"v":1,"id":1,"type":"lookup","drive":"G","confirmed":true}"#);
        assert_eq!(r["ok"], true, "{r}");
    }

    #[test]
    fn choosing_forwards_a_valid_index_only() {
        let fake = Fake::new();
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":1,"type":"choose_names","drive":"G","index":2}"#,
        );
        assert_eq!(r["ok"], true);
        assert_eq!(fake.chosen.get(), Some(2));
        assert_eq!(r["result"]["tracks"][0]["title"], "One");
        assert!(r["result"]["note"]
            .as_str()
            .unwrap()
            .contains("not checked"));
        for text in [
            r#"{"v":1,"id":1,"type":"choose_names","drive":"G"}"#,
            r#"{"v":1,"id":1,"type":"choose_names","drive":"G","index":0}"#,
            r#"{"v":1,"id":1,"type":"choose_names","drive":"G","index":-1}"#,
            r#"{"v":1,"id":1,"type":"choose_names","drive":"G","index":"2"}"#,
            r#"{"v":1,"id":1,"type":"choose_names","drive":"G","index":1001}"#,
            r#"{"v":1,"id":1,"type":"choose_names","index":1}"#,
        ] {
            let fresh = Fake::new();
            assert_eq!(reply_with(&fresh, text)["ok"], false, "{text}");
            assert_eq!(fresh.chosen.get(), None, "{text}");
        }
    }

    #[test]
    fn a_search_is_refused_unless_confirmed_and_given_a_sensible_text() {
        let fake = Fake::new();
        for text in [
            r#"{"v":1,"id":1,"type":"search_names","drive":"G","text":"Symphony"}"#,
            r#"{"v":1,"id":1,"type":"search_names","drive":"G","text":"Symphony","confirmed":false}"#,
            r#"{"v":1,"id":1,"type":"search_names","drive":"G","text":"Symphony","confirmed":"true"}"#,
            r#"{"v":1,"id":1,"type":"search_names","drive":"G","text":"  ","confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"search_names","drive":"G","confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"search_names","drive":"G","text":5,"confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"search_names","text":"Symphony","confirmed":true}"#,
        ] {
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
        }
        let long = "a".repeat(121);
        let text = format!(
            r#"{{"v":1,"id":1,"type":"search_names","drive":"G","text":"{long}","confirmed":true}}"#
        );
        assert_eq!(reply_with(&fake, &text)["ok"], false);
        assert!(fake.searches.borrow().is_empty(), "nothing may be asked");

        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"search_names","drive":"g","text":"Symphony No. 5","confirmed":true}"#,
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(*fake.searches.borrow(), ["Symphony No. 5"]);
        assert_eq!(r["result"]["candidates"][0]["title"], "Found");
        assert_eq!(r["result"]["candidates"][0]["approximate"], true);
    }

    #[test]
    fn choosing_a_search_result_needs_confirmation_and_a_valid_index() {
        let fake = Fake::new();
        for text in [
            r#"{"v":1,"id":1,"type":"choose_found","drive":"G","index":1}"#,
            r#"{"v":1,"id":1,"type":"choose_found","drive":"G","index":1,"confirmed":false}"#,
            r#"{"v":1,"id":1,"type":"choose_found","drive":"G","index":0,"confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"choose_found","drive":"G","index":1001,"confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"choose_found","drive":"G","confirmed":true}"#,
        ] {
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
        }
        assert_eq!(fake.found_chosen.get(), None);
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"choose_found","drive":"G","index":1,"confirmed":true}"#,
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(fake.found_chosen.get(), Some(1));
        assert_eq!(r["result"]["title"], "Found");
    }

    #[test]
    fn a_release_lookup_is_refused_unless_confirmed_and_given_a_sensible_text() {
        let fake = Fake::new();
        for text in [
            r#"{"v":1,"id":1,"type":"lookup_release","drive":"G","text":"x"}"#,
            r#"{"v":1,"id":1,"type":"lookup_release","drive":"G","text":"x","confirmed":false}"#,
            r#"{"v":1,"id":1,"type":"lookup_release","drive":"G","text":"x","confirmed":"true"}"#,
            r#"{"v":1,"id":1,"type":"lookup_release","drive":"G","text":" ","confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"lookup_release","drive":"G","confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"lookup_release","drive":"G","text":5,"confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"lookup_release","text":"x","confirmed":true}"#,
            r#"{"v":1,"id":1,"type":"lookup_release","drive":"G","text":"x","confirmed":true,"extra":1}"#,
        ] {
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
        }
        let long = "a".repeat(301);
        let text = format!(
            r#"{{"v":1,"id":1,"type":"lookup_release","drive":"G","text":"{long}","confirmed":true}}"#
        );
        assert_eq!(reply_with(&fake, &text)["ok"], false);
        assert!(
            fake.release_lookups.borrow().is_empty(),
            "nothing may be asked"
        );

        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"lookup_release","drive":"g","text":"https://musicbrainz.org/release/a0bb2d20-1b46-490f-8a17-d823603fa36a","confirmed":true}"#,
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(fake.release_lookups.borrow().len(), 1);
        assert_eq!(r["result"]["candidates"].as_array().unwrap().len(), 1);
        assert_eq!(r["result"]["candidates"][0]["title"], "Pasted");
        assert_eq!(r["result"]["candidates"][0]["approximate"], true);
        assert_eq!(
            r["result"]["candidates"][0]["from"],
            "MusicBrainz (by address)"
        );
        assert_eq!(r["result"]["notes"], json!([]));
    }

    #[test]
    fn choosing_a_looked_up_release_needs_its_id_and_sends_nothing() {
        let fake = Fake::new();
        for text in [
            r#"{"v":1,"id":1,"type":"choose_release","drive":"G"}"#,
            r#"{"v":1,"id":1,"type":"choose_release","drive":"G","release_id":"short"}"#,
            r#"{"v":1,"id":1,"type":"choose_release","drive":"G","release_id":7}"#,
            r#"{"v":1,"id":1,"type":"choose_release","release_id":"a0bb2d20-1b46-490f-8a17-d823603fa36a"}"#,
            r#"{"v":1,"id":1,"type":"choose_release","drive":"G","release_id":"a0bb2d20-1b46-490f-8a17-d823603fa36a","text":"x"}"#,
        ] {
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
        }
        assert!(fake.release_chosen.borrow().is_empty());
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"choose_release","drive":"G","release_id":"a0bb2d20-1b46-490f-8a17-d823603fa36a"}"#,
        );
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(
            *fake.release_chosen.borrow(),
            ["a0bb2d20-1b46-490f-8a17-d823603fa36a"]
        );
        assert_eq!(r["result"]["title"], "Pasted");
    }

    // ---- the rip requests and events ----

    fn start_text(extra: &str) -> String {
        format!(
            r#"{{"v":1,"id":1,"type":"start","drive":"G","flac_level":8,"cover":false,"cue":true,"subchannel":true{extra}}}"#
        )
    }

    #[test]
    fn a_rip_without_a_cover_starts_and_the_events_reach_the_page() {
        let fake = Fake::new();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let kept = seen.clone();
        let emit: Emit = Arc::new(move |t| kept.lock().unwrap().push(t));
        let reply: Value =
            serde_json::from_str(&handle_with(&fake, &start_text(""), &emit)).unwrap();
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["result"]["started"], true);
        assert_eq!(
            fake.started.borrow()[0],
            JobOptions {
                drive: 'G',
                flac_level: 8,
                cover: false,
                cue: true,
                subchannel: true
            }
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_rip_with_a_cover_needs_confirmed_true() {
        for extra in [
            "",
            r#","confirmed":false"#,
            r#","confirmed":"true""#,
            r#","confirmed":1"#,
        ] {
            let fake = Fake::new();
            let text = start_text(extra).replace(r#""cover":false"#, r#""cover":true"#);
            let r = reply_with(&fake, &text);
            assert_eq!(r["ok"], false, "{extra}");
            assert!(fake.started.borrow().is_empty(), "{extra} started a rip");
        }
        let fake = Fake::new();
        let text =
            start_text(r#","confirmed":true"#).replace(r#""cover":false"#, r#""cover":true"#);
        assert_eq!(reply_with(&fake, &text)["ok"], true);
        assert!(fake.started.borrow()[0].cover);
    }

    #[test]
    fn bad_start_requests_are_refused_and_start_nothing() {
        for text in [
            r#"{"v":1,"id":1,"type":"start","drive":"G"}"#,
            r#"{"v":1,"id":1,"type":"start","drive":"G","flac_level":9,"cover":false,"cue":true,"subchannel":true}"#,
            r#"{"v":1,"id":1,"type":"start","drive":"G","flac_level":-1,"cover":false,"cue":true,"subchannel":true}"#,
            r#"{"v":1,"id":1,"type":"start","drive":"G","flac_level":8,"cover":"no","cue":true,"subchannel":true}"#,
            r#"{"v":1,"id":1,"type":"start","drive":"G","flac_level":8,"cover":false,"cue":true}"#,
            r#"{"v":1,"id":1,"type":"start","flac_level":8,"cover":false,"cue":true,"subchannel":true}"#,
            r#"{"v":1,"id":1,"type":"start","drive":"G","flac_level":8,"cover":false,"cue":true,"subchannel":true,"overwrite":true}"#,
        ] {
            let fake = Fake::new();
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
            assert!(fake.started.borrow().is_empty(), "{text}");
        }
    }

    #[test]
    fn a_second_start_is_refused_by_the_backend() {
        let fake = Fake::new();
        assert_eq!(reply_with(&fake, &start_text(""))["ok"], true);
        let r = reply_with(&fake, &start_text(""));
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("already running"));
    }

    #[test]
    fn the_plan_lists_the_cover_request_only_when_a_cover_is_wanted() {
        let fake = Fake::new();
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":1,"type":"plan_rip","drive":"G","cover":true,"subchannel":true}"#,
        );
        assert_eq!(r["result"]["requests"][0]["host"], "coverartarchive.org");
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":1,"type":"plan_rip","drive":"G","cover":false,"subchannel":false}"#,
        );
        assert_eq!(r["result"]["requests"].as_array().unwrap().len(), 0);
        assert_eq!(
            reply_with(&fake, r#"{"v":1,"id":1,"type":"plan_rip","drive":"G"}"#)["ok"],
            false
        );
        // the scan flag is part of the plan (it changes the estimate), so it is required
        assert_eq!(
            reply_with(
                &fake,
                r#"{"v":1,"id":1,"type":"plan_rip","drive":"G","cover":true}"#
            )["ok"],
            false
        );
    }

    #[test]
    fn export_requests_are_checked_before_anything_happens() {
        let fake = Fake::new();
        for (fields, reason) in [
            (
                r#""type":"plan_export","profile":"warm","bits":24"#,
                "album",
            ),
            (r#""type":"plan_export","album":"a","bits":24"#, "profile"),
            (
                r#""type":"plan_export","album":7,"profile":"warm","bits":24"#,
                "album",
            ),
            (
                r#""type":"plan_export","album":"a","profile":"warm""#,
                "bits",
            ),
            (
                r#""type":"plan_export","album":"a","profile":"warm","bits":20"#,
                "bits",
            ),
            (
                r#""type":"plan_export","album":"a","profile":"warm","bits":"24""#,
                "bits",
            ),
            (
                r#""type":"plan_export","album":"a","profile":"warm","bits":24,"out":"C:\\x""#,
                "out",
            ),
            (
                r#""type":"start_export","album":"a","profile":"warm","bits":24"#,
                "replace",
            ),
            (
                r#""type":"start_export","album":"a","profile":"warm","bits":24,"replace":1"#,
                "replace",
            ),
            (
                r#""type":"start_export","album":"a","profile":"warm","bits":24,"replace":true,"path":"x""#,
                "path",
            ),
            (r#""type":"list_albums","dir":"C:\\""#, "dir"),
            (r#""type":"list_sound_profiles","dir":"C:\\""#, "dir"),
            (r#""type":"open_folder","export":"C:\\""#, "export"),
        ] {
            let r = reply_with(&fake, &format!(r#"{{"v":1,"id":1,{fields}}}"#));
            assert_eq!(r["ok"], false, "{fields}");
            assert!(r["error"].as_str().unwrap().contains(reason), "{r}");
        }
        assert!(fake.exports.borrow().is_empty());
    }

    #[test]
    fn export_requests_reach_the_engine_as_sent() {
        let fake = Fake::new();
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":1,"type":"plan_export","album":"a1","profile":"warm","bits":24}"#,
        );
        assert_eq!(r["result"]["replaces"], true);
        assert_eq!(r["result"]["missing_tracks"], json!([2]));
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"start_export","album":"a1","profile":"warm","bits":16,"replace":false}"#,
        );
        assert_eq!(r["result"]["started"], true);
        let choice = |bits| ExportChoice {
            album: "a1".into(),
            profile: "warm".into(),
            bits,
        };
        assert_eq!(
            *fake.exports.borrow(),
            [
                (choice(BitDepth::TwentyFour), None),
                (choice(BitDepth::Sixteen), Some(false))
            ]
        );
        let r = reply_with(&fake, r#"{"v":1,"id":3,"type":"list_sound_profiles"}"#);
        assert_eq!(r["result"]["profiles"][0]["id"], "reference");
        assert_eq!(r["result"]["profiles"][0]["neutral"], true);
        assert_eq!(r["result"]["profiles"][1]["neutral"], false);
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":4,"type":"open_folder","export":true}"#,
        );
        assert_eq!(r["result"]["opened"], "C:\\Music\\Enhanced");
    }

    /// The real backend on real files: no drive is touched by any of these requests.
    struct ExportWindow {
        folder: crate::album_list::tests::Folder,
        backend: DriveBackend,
        events: std::sync::mpsc::Receiver<Value>,
        emit: Emit,
    }

    impl ExportWindow {
        fn new(name: &str) -> ExportWindow {
            let folder = crate::album_list::tests::Folder::new(name);
            let rips = folder.0.join("Rips");
            let store =
                SettingsStore::new(folder.0.join("settings.json"), rips.display().to_string());
            let (tx, events) = std::sync::mpsc::channel();
            let tx = Mutex::new(tx);
            ExportWindow {
                backend: DriveBackend::new(store),
                events,
                emit: Arc::new(move |text| {
                    let _ = tx
                        .lock()
                        .unwrap()
                        .send(serde_json::from_str(&text).unwrap());
                }),
                folder,
            }
        }
        fn ask(&self, mut request: Value) -> Value {
            request["v"] = json!(1);
            request["id"] = json!(1);
            serde_json::from_str(&handle_with(
                &self.backend,
                &request.to_string(),
                &self.emit,
            ))
            .unwrap()
        }
        fn export(&self, profile: &str, bits: u32, replace: bool) -> Value {
            let album =
                self.ask(json!({"type": "list_albums"}))["result"]["albums"][0]["id"].clone();
            self.ask(json!({
                "type": "start_export", "album": album, "profile": profile, "bits": bits,
                "replace": replace,
            }))
        }
        /// Every event up to the end of the export.
        fn until_the_end(&self) -> Vec<Value> {
            let mut all = Vec::new();
            loop {
                let e = self
                    .events
                    .recv_timeout(std::time::Duration::from_secs(60))
                    .expect("an export always ends with an event");
                let end = e["event"] != "export_progress";
                all.push(e);
                if end {
                    break;
                }
            }
            while self.backend.runner.is_running() {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            assert!(self.events.try_recv().is_err(), "nothing follows the end");
            all
        }
    }

    #[test]
    fn an_export_from_the_window_gives_the_audio_of_the_command_line() {
        let w = ExportWindow::new("window");
        let album = w.folder.disc("Rips\\Band\\Album", 3, &[]);
        assert_eq!(w.export("warm", 24, false)["result"]["started"], true);
        let events = w.until_the_end();

        let end = events.last().unwrap();
        assert_eq!(end["event"], "export_finished", "{end}");
        assert_eq!(end["profile"], "Warm");
        assert_eq!(end["tracks"][2]["file"], "03 - T.flac");
        let steps: Vec<(String, u64)> = events[..events.len() - 1]
            .iter()
            .map(|e| {
                (
                    e["stage"].as_str().unwrap().to_string(),
                    e["track"].as_u64().unwrap(),
                )
            })
            .collect();
        let mut order = steps.clone();
        order.dedup();
        let want: Vec<(String, u64)> = ["measuring", "writing"]
            .iter()
            .flat_map(|s| (1..=3).map(|t| (s.to_string(), t)))
            .collect();
        assert_eq!(order, want);
        assert_eq!(events[events.len() - 2]["percent"], 100);

        let made = PathBuf::from(end["folder"].as_str().unwrap());
        let profile = enhance_cmd::find_profile("warm", std::path::Path::new("none")).unwrap();
        let request = enhance_cmd::request(
            &album,
            &w.folder.0.join("Command line"),
            profile,
            BitDepth::TwentyFour,
            false,
        );
        let hooks = enhance::Hooks {
            progress: &|_| {},
            stop: &|| false,
        };
        let other = enhance::export(&request, &hooks).unwrap();
        for t in &other.manifest.tracks {
            let read = |dir: &std::path::Path| {
                let mut all = Vec::new();
                flac_output::read_samples(&dir.join(&t.file), |b| {
                    all.extend_from_slice(b);
                    Ok::<(), flac_output::FlacError>(())
                })
                .unwrap();
                all
            };
            assert!(read(&made) == read(&other.folder), "{}", t.file);
        }

        // The new folder is no album to export again, and is replaced only when that was said.
        let albums = w.ask(json!({"type": "list_albums"}));
        assert_eq!(albums["result"]["albums"].as_array().unwrap().len(), 1);
        let id = &albums["result"]["albums"][0]["id"];
        let plan =
            w.ask(json!({"type": "plan_export", "album": id, "profile": "warm", "bits": 16}));
        assert_eq!(plan["result"]["replaces"], true, "{plan}");
        w.export("warm", 16, false);
        let refused = w.until_the_end().pop().unwrap();
        assert_eq!(refused["event"], "export_stopped");
        assert_eq!(refused["kind"], "failed");
        w.export("warm", 16, true);
        assert_eq!(w.until_the_end().pop().unwrap()["bits"], 16);
    }

    #[test]
    fn a_rip_and_an_export_exclude_each_other_and_cancel_reaches_the_export() {
        let w = ExportWindow::new("busy");
        w.folder.disc("Rips\\Band\\Album", 1, &[]);
        w.backend
            .runner
            .start(|cancel| {
                while !cancel.is_cancelled() {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            })
            .unwrap();
        let refused = w.export("warm", 24, false);
        assert!(refused["error"]
            .as_str()
            .unwrap()
            .contains("a rip or an export"));
        assert_eq!(
            w.ask(json!({"type": "cancel"}))["result"]["cancelled"],
            true
        );
        while w.backend.runner.is_running() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }

        // Stop at the first sign of life.
        let out = w.folder.0.join("Rips");
        let id = list_albums(&out).albums[0].id.clone();
        let choice = ExportChoice {
            album: id,
            profile: "warm".into(),
            bits: BitDepth::Sixteen,
        };
        let request =
            export_job::resolve(&choice, &out, std::path::Path::new("none"), false).unwrap();
        let cancel = mmc_transport::CancelToken::new();
        let (folder, end) = export_job::run(&request, &cancel, &|_| cancel.cancel());
        assert!(folder.is_none() && end.contains("\"cancelled\""), "{end}");
        assert!(!out.join("Enhanced").exists());
    }

    #[test]
    fn an_unknown_album_or_profile_starts_nothing() {
        let w = ExportWindow::new("unknown");
        w.folder.disc("Rips\\Band\\Album", 1, &[]);
        assert!(w.export("nope", 24, false)["error"]
            .as_str()
            .unwrap()
            .contains("no sound profile"));
        let r = w.ask(json!({
            "type": "start_export", "album": "..\\..", "profile": "warm", "bits": 24, "replace": false,
        }));
        assert!(r["error"].as_str().unwrap().contains("no longer"));
        assert!(!w.backend.runner.is_running());
    }

    #[test]
    fn cancel_and_open_folder_pass_through() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":1,"type":"cancel"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["result"]["cancelled"], false);
        assert_eq!(fake.cancels.get(), 1);
        let r = reply_with(&fake, r#"{"v":1,"id":2,"type":"open_folder"}"#);
        assert_eq!(r["ok"], false);
        assert!(reply_with(&fake, r#"{"v":1,"id":3,"type":"cancel","x":1}"#)["ok"] == false);
    }

    #[test]
    fn events_become_id_less_json_messages() {
        let one = |e: &Event| serde_json::from_str::<Value>(&event_json(e)).unwrap();
        let p = one(&Event::Pass {
            track: 2,
            pass: 1,
            done: 5,
            total: 10,
        });
        assert_eq!(p["event"], "progress");
        assert_eq!(
            (p["track"].as_u64(), p["done"].as_u64(), p["total"].as_u64()),
            (Some(2), Some(5), Some(10))
        );
        assert!(p.get("id").is_none());
        assert_eq!(p["v"], 1);
        let s = one(&Event::Step {
            name: "rip".into(),
            state: "started".into(),
            detail: String::new(),
        });
        assert_eq!(s["event"], "step");
        assert_eq!(
            one(&Event::TrackDone {
                track: 1,
                status: "secure".into()
            })["status"],
            "secure"
        );
        assert_eq!(one(&Event::Encoding { track: 3 })["event"], "encoding");
        assert_eq!(one(&Event::Retry { track: 1, lba: 9 })["lba"], 9);
        assert_eq!(one(&Event::Note("hi".into()))["text"], "hi");
        let t = one(&Event::TrackStart {
            track: 1,
            first_lba: 0,
            last_lba: 9,
            sectors: 10,
        });
        assert_eq!(t["event"], "track_start");
    }

    #[test]
    fn the_end_of_a_rip_is_a_finished_or_a_stopped_event() {
        use workflow::{DiscSummary, SummaryInput, TrackEntry};
        let summary = DiscSummary::build(SummaryInput {
            tool_name: "discovery".into(),
            tool_version: "0.1.0".into(),
            generated_utc: "2026-11-04T10:00:00Z".into(),
            drive: "ACME".into(),
            offset_validated: false,
            audio_tracks_expected: 1,
            run_status: "completed".into(),
            tracks: vec![TrackEntry {
                number: 1,
                status: "secure".into(),
                flac_ok: true,
                database_match: false,
                file: "01.flac".into(),
            }],
            steps: vec![],
            requests: vec![],
        });
        let out = AutoOutcome {
            text: String::new(),
            exit_code: 0,
            summary: Some(summary),
            summary_path: Some(PathBuf::from("D:\\Rips\\Band\\Album\\disc-summary.json")),
            end_message: None,
            failed: vec![],
        };
        let v: Value = serde_json::from_str(&end_json(&out, 702)).unwrap();
        assert_eq!(v["event"], "finished");
        assert_eq!(v["state"], "securely_extracted_not_database_verified");
        assert_eq!(v["state_text"], "Securely extracted, not database verified");
        assert_eq!(v["tracks"][0]["status"], "secure");
        assert!(v["album_dir"].as_str().unwrap().ends_with("Album"));
        assert_eq!(v["tracks"][0]["flac_check"], "passed");
        assert_eq!(v["run_status"], "completed");
        assert!(v["run_text"].is_null());

        let cancelled = DiscSummary::build(SummaryInput {
            tool_name: "discovery".into(),
            tool_version: "0.1.0".into(),
            generated_utc: "2026-11-04T10:00:00Z".into(),
            drive: "ACME".into(),
            offset_validated: false,
            audio_tracks_expected: 1,
            run_status: "cancelled".into(),
            tracks: vec![TrackEntry {
                number: 1,
                status: "incomplete".into(),
                flac_ok: false,
                database_match: false,
                file: "track01.pcm.partial".into(),
            }],
            steps: vec![],
            requests: vec![],
        });
        let out = AutoOutcome {
            text: String::new(),
            exit_code: 130,
            summary: Some(cancelled),
            summary_path: None,
            end_message: None,
            failed: vec![],
        };
        let v: Value = serde_json::from_str(&end_json(&out, 11)).unwrap();
        assert_eq!(v["activity"]["tracks"], json!([]), "nothing was timed");
        let timing = crate::rip_activity::TrackTiming {
            number: 1,
            sectors: 750,
            read_seconds: 4.0,
            encode_seconds: 1.0,
            retries: 0,
        };
        let v: Value = serde_json::from_str(&end_json_with(&out, 11, &[timing])).unwrap();
        assert_eq!(v["activity"]["tracks"][0]["number"], 1);
        assert_eq!(v["activity"]["tracks"][0]["speed_tenths"], 25);
        assert!(
            v["activity"]["tracks"][0]["flac_bytes"].is_null(),
            "a partial file has no FLAC size"
        );
        let v: Value = serde_json::from_str(&end_json(&out, 11)).unwrap();
        assert_eq!(v["run_status"], "cancelled");
        assert!(v["run_text"]
            .as_str()
            .unwrap()
            .starts_with("Cancelled by you."));
        assert_eq!(
            v["tracks"][0]["flac_check"],
            "not run (the track did not finish)"
        );

        let stopped = AutoOutcome {
            text: "[failed] rip: x".into(),
            exit_code: 2,
            summary: None,
            summary_path: None,
            end_message: Some("output already exists".into()),
            failed: vec![],
        };
        let v: Value = serde_json::from_str(&end_json(&stopped, 0)).unwrap();
        assert_eq!(v["event"], "stopped");
        assert_eq!(v["kind"], "needs_choice");
        assert_eq!(v["message"], "output already exists");
        let failed = AutoOutcome {
            exit_code: 3,
            end_message: None,
            ..stopped
        };
        let v: Value = serde_json::from_str(&end_json(&failed, 0)).unwrap();
        assert_eq!(v["kind"], "failed");
    }

    #[test]
    fn the_end_of_a_rip_names_the_tracks_that_failed_and_why() {
        use workflow::{DiscSummary, SummaryInput, TrackEntry};
        let summary = DiscSummary::build(SummaryInput {
            tool_name: "FlacRipper".into(),
            tool_version: "0.1.0".into(),
            generated_utc: "2026-11-05T12:00:00Z".into(),
            drive: "TEST Drive".into(),
            offset_validated: false,
            audio_tracks_expected: 2,
            run_status: "timed_out".into(),
            tracks: vec![TrackEntry {
                number: 1,
                status: "secure".into(),
                flac_ok: true,
                database_match: false,
                file: "01 - A.flac".into(),
            }],
            steps: vec![],
            requests: vec![],
        });
        let out = AutoOutcome {
            text: String::new(),
            exit_code: 1,
            summary: Some(summary),
            summary_path: None,
            end_message: None,
            failed: vec![crate::rip_cmd::FailedTrack {
                number: 2,
                reason: "it did not finish within the time allowed for a track (30 minutes)".into(),
            }],
        };
        let v: Value = serde_json::from_str(&end_json(&out, 1900)).unwrap();
        assert_eq!(v["run_status"], "timed_out");
        assert!(v["run_text"].as_str().unwrap().contains("took too long"));
        assert_eq!(v["failed_tracks"][0]["number"], 2);
        assert!(v["failed_tracks"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("30 minutes"));
        let clean = AutoOutcome {
            failed: vec![],
            ..out
        };
        let v: Value = serde_json::from_str(&end_json(&clean, 1900)).unwrap();
        assert_eq!(v["failed_tracks"], json!([]));
    }

    #[test]
    fn the_cover_is_handed_over_as_a_data_url_or_as_nothing() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":1,"type":"get_cover","drive":"G"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["result"]["data_url"], Value::Null);
        *fake.cover.borrow_mut() = Some("data:image/png;base64,AAAA".to_string());
        let r = reply_with(&fake, r#"{"v":1,"id":2,"type":"get_cover","drive":"G"}"#);
        assert_eq!(r["result"]["data_url"], "data:image/png;base64,AAAA");
        // It takes no path: the page cannot ask for any other file.
        for text in [
            r#"{"v":1,"id":3,"type":"get_cover","path":"C:\\Windows\\win.ini"}"#,
            r#"{"v":1,"id":3,"type":"get_cover"}"#,
            r#"{"v":1,"id":3,"type":"get_cover","drive":"G","x":1}"#,
        ] {
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
        }
    }

    #[test]
    fn a_dropped_picture_is_staged_applied_and_removed_without_any_path_from_the_page() {
        let fake = Fake::new();
        let ask = |text: &str| reply_with(&fake, text);
        let s = ask(r#"{"v":1,"id":1,"type":"stage_cover","drive":"G"}"#);
        assert_eq!(s["result"]["has_current"], false);
        assert_eq!(s["result"]["width"], 300);
        let a = ask(r#"{"v":1,"id":2,"type":"apply_cover","drive":"G","replace":false}"#);
        assert_eq!(a["result"]["data_url"], "data:image/png;base64,NEW");
        let a = ask(r#"{"v":1,"id":3,"type":"apply_cover","drive":"G","replace":false}"#);
        assert_eq!(a["ok"], false, "a stored cover needs replace:true");
        assert_eq!(ask(r#"{"v":1,"id":4,"type":"discard_cover"}"#)["ok"], true);
        let r = ask(r#"{"v":1,"id":5,"type":"remove_cover","drive":"G"}"#);
        assert_eq!(r["result"]["removed"], true);
        for text in [
            r#"{"v":1,"id":6,"type":"stage_cover","drive":"G","path":"C:\x.png"}"#,
            r#"{"v":1,"id":6,"type":"stage_cover"}"#,
            r#"{"v":1,"id":6,"type":"apply_cover","drive":"G"}"#,
            r#"{"v":1,"id":6,"type":"apply_cover","drive":"G","replace":"yes"}"#,
            r#"{"v":1,"id":6,"type":"remove_cover","drive":"G","path":"C:\x"}"#,
            r#"{"v":1,"id":6,"type":"discard_cover","drive":"G"}"#,
        ] {
            assert_eq!(ask(text)["ok"], false, "{text}");
        }
        assert_eq!(dropped_json(), r#"{"event":"dropped","v":1}"#);
    }

    #[test]
    fn a_cover_is_never_changed_while_a_rip_runs() {
        let backend = DriveBackend::standard();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        backend
            .runner
            .start(move |_cancel| {
                let _ = wait.recv();
            })
            .unwrap();
        for said in [
            backend.stage_cover('G').map(|_| ()),
            backend.apply_cover('G', true).map(|_| ()),
            backend.remove_cover('G').map(|_| ()),
        ] {
            assert!(said.unwrap_err().contains("a rip or an export is running"));
        }
        let _ = release.send(());
    }

    #[test]
    fn eject_takes_one_drive_letter_and_nothing_else() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":1,"type":"eject","drive":"g"}"#);
        assert_eq!(r["ok"], true);
        assert_eq!(r["result"]["ejected"], true);
        assert_eq!(*fake.ejects.borrow(), vec!['G']);
        for text in [
            r#"{"v":1,"id":2,"type":"eject"}"#,
            r#"{"v":1,"id":2,"type":"eject","drive":"GG"}"#,
            r#"{"v":1,"id":2,"type":"eject","drive":"G:"}"#,
            r#"{"v":1,"id":2,"type":"eject","drive":"G","path":"C:\\"}"#,
        ] {
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
        }
        assert_eq!(
            fake.ejects.borrow().len(),
            1,
            "no refused request reached the backend"
        );
    }

    #[test]
    fn the_tray_is_never_opened_while_a_rip_runs() {
        let backend = DriveBackend::standard();
        let (release, wait) = std::sync::mpsc::channel::<()>();
        backend
            .runner
            .start(move |_cancel| {
                let _ = wait.recv();
            })
            .unwrap();
        let err = backend.eject('G').unwrap_err();
        assert!(err.contains("a rip or an export is running"), "{err}");
        let _ = release.send(());
    }

    #[test]
    fn a_cover_lookup_is_refused_unless_confirmed_and_sends_nothing_when_planned() {
        let fake = Fake::new();
        let plan = reply_with(&fake, r#"{"v":1,"id":1,"type":"plan_cover","drive":"G"}"#);
        assert_eq!(plan["ok"], true);
        assert_eq!(plan["result"]["requests"][0]["host"], "coverartarchive.org");
        assert_eq!(plan["result"]["have_cover"], false);
        assert_eq!(fake.cover_fetches.get(), 0, "planning sends nothing");
        for text in [
            r#"{"v":1,"id":2,"type":"fetch_cover","drive":"G"}"#,
            r#"{"v":1,"id":2,"type":"fetch_cover","drive":"G","confirmed":false}"#,
            r#"{"v":1,"id":2,"type":"fetch_cover","drive":"G","confirmed":"yes"}"#,
            r#"{"v":1,"id":2,"type":"fetch_cover","confirmed":true}"#,
            r#"{"v":1,"id":2,"type":"fetch_cover","drive":"G","confirmed":true,"url":"http://x"}"#,
        ] {
            assert_eq!(reply_with(&fake, text)["ok"], false, "{text}");
        }
        assert_eq!(
            fake.cover_fetches.get(),
            0,
            "no refused request reached the backend"
        );
    }

    #[test]
    fn a_confirmed_cover_lookup_hands_back_the_picture_and_a_later_plan_needs_no_request() {
        let fake = Fake::new();
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":1,"type":"fetch_cover","drive":"G","confirmed":true}"#,
        );
        assert_eq!(r["ok"], true);
        assert_eq!(r["result"]["state"], "saved");
        assert_eq!(r["result"]["data_url"], "data:image/png;base64,AAAA");
        assert_eq!(fake.cover_fetches.get(), 1);
        let plan = reply_with(&fake, r#"{"v":1,"id":2,"type":"plan_cover","drive":"G"}"#);
        assert_eq!(plan["result"]["have_cover"], true);
        assert_eq!(plan["result"]["requests"], json!([]));
    }

    #[test]
    fn a_saved_cover_is_planned_without_a_request_with_or_without_names() {
        for uses_names in [false, true] {
            let (request, note) = rip_cover_plan(uses_names, false, true);
            assert_eq!(request, None);
            assert!(note.unwrap().contains("already saved"));
        }
        assert!(rip_cover_plan(true, false, false).0.is_some());
        assert_eq!(rip_cover_plan(false, false, false).0, None);
        let (request, note) = rip_cover_plan(true, true, false);
        assert_eq!(request, None, "no release, nothing to ask the Archive");
        assert!(note.unwrap().contains("no MusicBrainz release"));
    }

    #[test]
    fn the_plan_carries_the_estimate_with_its_basis_in_words() {
        let fake = Fake::new();
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":1,"type":"plan_rip","drive":"G","cover":false,"subchannel":true}"#,
        );
        let e = &r["result"]["estimate"];
        assert_eq!(e["total_seconds"], 1036);
        assert_eq!(e["scan_seconds"], 8);
        assert_eq!(e["basis"]["kind"], "history");
        assert_eq!(e["basis"]["samples"], 3);
        assert_eq!(e["basis_words"], "based on this drive's last 3 rips");
        let r = reply_with(
            &fake,
            r#"{"v":1,"id":2,"type":"plan_rip","drive":"G","cover":false,"subchannel":false}"#,
        );
        assert_eq!(r["result"]["estimate"]["scan_seconds"], 0);
    }

    #[test]
    fn the_eta_event_is_id_less_json_with_plain_numbers() {
        let v: Value = serde_json::from_str(&event_json(&Event::Eta {
            elapsed: 65,
            remaining: 912,
            estimating: false,
            speed_tenths: Some(82),
            permille: 125,
        }))
        .unwrap();
        assert_eq!(v["event"], "eta");
        assert_eq!(v["elapsed"], 65);
        assert_eq!(v["remaining"], 912);
        assert_eq!(v["estimating"], false);
        assert_eq!(v["speed_x"], 8.2);
        assert_eq!(v["fraction"], 0.125);
        assert!(v.get("id").is_none());
        let v: Value = serde_json::from_str(&event_json(&Event::Eta {
            elapsed: 1,
            remaining: 1000,
            estimating: true,
            speed_tenths: None,
            permille: 0,
        }))
        .unwrap();
        assert_eq!(v["speed_x"], Value::Null);
    }

    #[test]
    fn the_finished_event_says_how_long_the_rip_really_took() {
        use workflow::{DiscSummary, SummaryInput};
        let summary = DiscSummary::build(SummaryInput {
            tool_name: "discovery".into(),
            tool_version: "0.1.0".into(),
            generated_utc: "2026-11-04T10:00:00Z".into(),
            drive: "ACME".into(),
            offset_validated: false,
            audio_tracks_expected: 0,
            run_status: "completed".into(),
            tracks: vec![],
            steps: vec![],
            requests: vec![],
        });
        let out = AutoOutcome {
            text: String::new(),
            exit_code: 0,
            summary: Some(summary),
            summary_path: None,
            end_message: None,
            failed: vec![],
        };
        let v: Value = serde_json::from_str(&end_json(&out, 702)).unwrap();
        assert_eq!(v["took_seconds"], 702);
    }
}
