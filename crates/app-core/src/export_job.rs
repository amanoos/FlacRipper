//! The export as the window runs it: a choice by ids, a plan to look at first, then a job that
//! reports through events. The audio work is the same code the command line uses.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use enhance::{EnhanceError, Export, ExportRequest, Hooks, Progress, Stage};
use flac_output::BitDepth;
use mmc_transport::CancelToken;
use serde_json::{json, Value};

use crate::album_list::{find_album, AlbumList};
use crate::enhance_cmd::{find_profile, notes, request};
use crate::ipc::PROTOCOL_VERSION;

/// What the person chose on the Export screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportChoice {
    /// An id from the album list.
    pub album: String,
    /// The id of a sound profile.
    pub profile: String,
    pub bits: BitDepth,
}

/// What an export would do, checked but not started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportPlanView {
    pub destination: String,
    pub tracks: usize,
    /// An earlier export is there, which would be replaced.
    pub replaces: bool,
    pub missing_tracks: Vec<u32>,
}

/// Turn the page's ids into a request; only folders and profiles found here can be meant.
pub fn resolve(
    choice: &ExportChoice,
    out_dir: &Path,
    profiles_dir: &Path,
    overwrite: bool,
) -> Result<ExportRequest, String> {
    let album = find_album(out_dir, &choice.album)?;
    let profile = find_profile(&choice.profile, profiles_dir)?;
    Ok(request(&album, out_dir, profile, choice.bits, overwrite))
}

/// Look at the disc and the destination. An earlier export that must not be replaced is an error
/// here already, so the page never offers to.
pub fn plan(mut request: ExportRequest) -> Result<ExportPlanView, String> {
    request.overwrite = true;
    let album = enhance::check(&request).map_err(|e| e.to_string())?;
    Ok(ExportPlanView {
        destination: request.destination.display().to_string(),
        tracks: album.tracks.len(),
        replaces: request.destination.exists(),
        missing_tracks: album.missing(),
    })
}

/// Run the export and push its progress. Returns the new folder, if there is one, and the last
/// event, `export_finished` or `export_stopped`, for the caller to push when it is ready.
pub fn run(
    request: &ExportRequest,
    cancel: &CancelToken,
    emit: &dyn Fn(String),
) -> (Option<PathBuf>, String) {
    let started = Instant::now();
    let last = Mutex::new(None);
    let progress = |p: Progress| {
        let key = (p.stage, p.track, percent(p.track_done, p.track_total));
        if let Ok(mut last) = last.lock() {
            if last.replace(key) != Some(key) {
                emit(progress_json(&p));
            }
        }
    };
    let hooks = Hooks {
        progress: &progress,
        stop: &|| cancel.is_cancelled(),
    };
    match enhance::export(request, &hooks) {
        Ok(done) => {
            let end = finished_json(&done, started.elapsed().as_secs());
            (Some(done.folder), end)
        }
        Err(e) => {
            let kind = match e {
                EnhanceError::Cancelled => "cancelled",
                _ => "failed",
            };
            let end = json!({ "kind": kind, "message": e.to_string() });
            (None, event("export_stopped", end))
        }
    }
}

fn percent(done: u64, total: u64) -> u64 {
    (done * 100).checked_div(total).unwrap_or(100)
}

fn event(name: &str, mut fields: Value) -> String {
    fields["v"] = json!(PROTOCOL_VERSION);
    fields["event"] = json!(name);
    fields.to_string()
}

fn progress_json(p: &Progress) -> String {
    let stage = match p.stage {
        Stage::Measuring => "measuring",
        Stage::Writing => "writing",
    };
    event(
        "export_progress",
        json!({
            "stage": stage,
            "track": p.track,
            "track_percent": percent(p.track_done, p.track_total),
            "percent": percent(p.done, p.total),
        }),
    )
}

fn finished_json(done: &Export, took_seconds: u64) -> String {
    let m = &done.manifest;
    event(
        "export_finished",
        json!({
            "folder": done.folder.display().to_string(),
            "profile": m.profile.name,
            "bits": m.output_bits,
            "tracks": m.tracks.iter()
                .map(|t| json!({ "number": t.number, "file": t.file }))
                .collect::<Vec<_>>(),
            "notes": notes(done),
            "took_seconds": took_seconds,
        }),
    )
}

pub fn albums_json(list: &AlbumList) -> Value {
    json!({
        "albums": list.albums.iter()
            .map(|a| json!({ "id": a.id, "name": a.name, "tracks": a.tracks }))
            .collect::<Vec<_>>(),
        "unreadable": list.unreadable,
    })
}

pub fn profiles_json(list: &[enhance::ListedProfile], dir: &Path) -> Value {
    let profiles: Vec<Value> = list
        .iter()
        .filter_map(|l| {
            let p = l.profile.as_ref().ok()?;
            Some(json!({ "id": p.id, "name": p.name, "neutral": p.is_neutral() }))
        })
        .collect();
    let invalid: Vec<Value> = list
        .iter()
        .filter_map(|l| {
            let e = l.profile.as_ref().err()?;
            Some(json!({ "file": l.file, "error": e.to_string() }))
        })
        .collect();
    json!({ "profiles": profiles, "invalid": invalid, "folder": dir.display().to_string() })
}

pub fn plan_json(p: &ExportPlanView) -> Value {
    json!({
        "destination": p.destination,
        "tracks": p.tracks,
        "replaces": p.replaces,
        "missing_tracks": p.missing_tracks,
    })
}
