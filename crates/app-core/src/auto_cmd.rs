//! `auto`: one command for a whole disc. It chains the steps that already exist as separate
//! commands (disc check, MusicBrainz lookup, cover, sub-channel scan, whole-disc rip with FLAC,
//! cover, scan and CUE) in a fixed order, stops at the first thing that needs a person, and ends
//! with a disc summary. It adds no new way of reading the disc or of using the network.
//!
//! Network steps run only with `--online`, each announced before it is sent; the contact is
//! given at run time and never written to any file. The disc and the network are reached through
//! `Ports`, so the tests use neither.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use cover_art::Size;
use cover_art_fetch::Outcome;
use drive_characterization::ValidationSet;
use drive_discovery::Toc;
use musicbrainz_fetch::Contact;
use workflow::{
    run_steps_observed, DiscSummary, RequestEntry, Step, StepOutcome, SummaryInput, TrackEntry,
};

use crate::cover_cmd::{self, FetchArgs};
use crate::events::{Event, EventSink};
use crate::musicbrainz_cmd::{self, Disc};
use crate::names;
use crate::read_test::Failure;
use crate::rip_cmd::{FailedTrack, FlacArgs, RipArgs};
use crate::sources::{lookup_chain, render_sourced, Pick, Source, Sourced, ORDER};

/// What the user asked for.
#[derive(Debug, Clone)]
pub struct AutoArgs {
    pub out: PathBuf,
    pub overwrite: bool,
    pub online: bool,
    pub contact: Option<String>,
    pub metadata: Option<PathBuf>,
    pub cd_text: bool,
    pub pick: Option<Pick>,
    /// A MusicBrainz release address (or ID) the person named for this disc. Needs `online`.
    pub release: Option<String>,
    pub no_cover: bool,
    pub no_subchannel: bool,
    pub no_cue: bool,
    pub dry_run: bool,
    pub offset: Option<i32>,
    pub max_reads: u32,
    pub flac_level: u8,
    pub accuraterip_entry: Option<PathBuf>,
    pub ctdb_response: Option<PathBuf>,
    /// Leave the MusicBrainz step out: the names are the caller's business (the window asks
    /// for them itself, with its own confirmation).
    pub no_lookup: bool,
    /// Delete the `.pcm` working files once every track has a FLAC file that passed its check
    /// (the window does; the command line keeps them unless `rip --delete-pcm` is used).
    pub delete_pcm_when_done: bool,
}

/// What the whole-disc rip came to, reduced to what the summary needs.
#[derive(Debug, Clone)]
pub struct RipSummary {
    pub exit_code: u8,
    pub run_status: String,
    pub tracks: Vec<TrackEntry>,
    /// The rip logs and FLAC files, for the step record.
    pub files: Vec<String>,
    /// The folder the tracks were written to; the summary goes there.
    pub album_dir: Option<PathBuf>,
    /// The tracks that did not come out, and why.
    pub failed: Vec<FailedTrack>,
}

type MbFetch<'a> = Box<dyn FnMut(&str, &Contact) -> Result<String, String> + 'a>;
type CtdbFetch<'a> = Box<dyn FnMut(&str) -> Result<String, String> + 'a>;
type CoverFetch<'a> = Box<dyn FnMut(&str, &Contact) -> Result<Outcome, String> + 'a>;
type ScanPort<'a> = Box<dyn FnMut(&Toc, &Path, bool) -> Result<String, Failure> + 'a>;
type RipPort<'a> = Box<dyn FnMut(&RipArgs) -> Result<RipSummary, Failure> + 'a>;

/// Everything `auto` reaches outside itself: the drive and the network.
pub struct Ports<'a> {
    pub read_toc: Box<dyn FnMut() -> Result<Toc, Failure> + 'a>,
    /// Vendor, product and firmware revision of the drive, when known.
    pub identity: Option<(String, String, String)>,
    pub mb_fetch: MbFetch<'a>,
    /// Ask CTDB for the disc's names, when MusicBrainz cannot give them.
    pub ctdb_fetch: CtdbFetch<'a>,
    pub cover_fetch: CoverFetch<'a>,
    /// Scan the sub-channel of the disc and save the scan file at the path (overwrite flag).
    pub scan: ScanPort<'a>,
    pub rip: RipPort<'a>,
    /// Where step changes are reported as they happen.
    pub events: EventSink,
    pub generated_utc: String,
    pub tool_name: String,
    pub tool_version: String,
    pub drive_label: String,
}

struct Ctx<'a> {
    args: AutoArgs,
    ports: Ports<'a>,
    toc: Option<Toc>,
    metadata: Option<PathBuf>,
    cover: Option<PathBuf>,
    scan: Option<PathBuf>,
    offset: Option<i32>,
    offset_validated: bool,
    /// The release ID taken from `args.release`, checked before anything was read or sent.
    release_id: Option<String>,
    /// The tag of the disc in the drive (set by the disc step).
    tag: String,
    rip: Option<RipSummary>,
    /// Network requests sent so far (host and purpose only).
    requests: Vec<RequestEntry>,
}

// ---- file names inside --out ----

// The files that belong to one disc carry the disc's tag (`names::disc_tag`), so a folder can hold
// many discs and a disc never picks up another's names, cover or scan.
use crate::names::{album_path, cover_path, disc_dir, disc_tag, scan_path};

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into(),
    )
}

/// The contact for the requests: the one given with `--contact` or `FLACRIPPER_CONTACT`, else the
/// built-in project page. A contact that is given but unusable is refused, never replaced.
impl Ctx<'_> {
    /// The folder of this disc (see `names::disc_dir`), or `None` when the names come from the
    /// disc's CD-Text, which is read only while ripping, so the folder is not known beforehand.
    fn disc_dir(&self) -> Option<PathBuf> {
        if self.args.cd_text && self.metadata.is_none() {
            return None;
        }
        Some(disc_dir(
            &self.args.out,
            &self.tag,
            self.metadata.as_deref(),
        ))
    }

    /// Where the files made for this disc go: its folder, else the output folder.
    fn disc_folder(&self) -> PathBuf {
        self.disc_dir().unwrap_or_else(|| self.args.out.clone())
    }
}

fn contact_for(args: &AutoArgs) -> Result<Contact, Failure> {
    match args.contact.as_deref() {
        None => Ok(Contact::project()),
        Some(given) => Contact::new(given)
            .map_err(|e| Failure::Usage(format!("--contact: {e}. Nothing was read or sent."))),
    }
}

fn done(detail: String, files: Vec<String>) -> StepOutcome {
    StepOutcome::Done {
        detail,
        files,
        requests: vec![],
    }
}

// ---- the offset ----

type Identity = (String, String, String);

/// The offset to use, whether a recorded measurement validates it, and a sentence about it.
pub fn resolve_offset(
    given: Option<i32>,
    identity: Option<&Identity>,
) -> (Option<i32>, bool, String) {
    let set = ValidationSet::bundled();
    let validated_for = |o: i32| identity.is_some_and(|(v, p, r)| set.lookup(v, p, r, o).is_some());
    if let Some(o) = given {
        let validated = validated_for(o);
        let how = if validated {
            format!("offset {o:+} (given; validated for this drive model and firmware)")
        } else {
            format!("offset {o:+} (given; not validated for this drive)")
        };
        return (Some(o), validated, how);
    }
    // The drive's validated offset is not applied by itself: it cannot be applied to the last
    // track (the drive cannot read into the lead-out), and the rip refuses rather than lose the
    // end of the disc. The owner chose native alignment as the default (2026-11-04).
    let own = identity.and_then(|(v, p, r)| {
        let mut found = set
            .validations
            .iter()
            .filter(|x| set.lookup(v, p, r, x.correction_samples).is_some());
        match (found.next(), found.next()) {
            (Some(only), None) => Some(only.correction_samples),
            _ => None,
        }
    });
    let why = match own {
        Some(o) => format!(
            "this drive has a validated {o:+} offset, but it cannot be applied to the last track \
             (the drive cannot read into the lead-out); set the read offset to {o} to use it anyway"
        ),
        None => "this drive has no validated offset".to_string(),
    };
    (
        None,
        false,
        format!(
            "no offset applied (the drive's native alignment): {why}; the disc cannot reach the \
             database-match state"
        ),
    )
}

// ---- steps ----

struct DiscStep;
struct LookupStep;
struct CoverStep;
struct ScanStep;
struct RipStep;

impl<'a> Step<Ctx<'a>> for DiscStep {
    fn name(&self) -> &'static str {
        "disc"
    }
    fn needs_network(&self) -> bool {
        false
    }
    fn run(&mut self, ctx: &mut Ctx<'a>) -> StepOutcome {
        let toc = match (ctx.ports.read_toc)() {
            Ok(t) => t,
            Err(e) => return StepOutcome::Failed(e.to_string()),
        };
        let audio = toc.audio_tracks().count();
        if audio == 0 {
            return StepOutcome::Failed("the disc has no audio track".to_string());
        }
        let (offset, validated, how) = resolve_offset(ctx.args.offset, ctx.ports.identity.as_ref());
        ctx.offset = offset;
        ctx.offset_validated = validated;
        ctx.tag = disc_tag(&toc);
        ctx.toc = Some(toc);
        done(format!("{audio} audio tracks; {how}"), vec![])
    }
}

impl<'a> Step<Ctx<'a>> for LookupStep {
    fn name(&self) -> &'static str {
        "musicbrainz"
    }
    fn needs_network(&self) -> bool {
        true
    }
    fn run(&mut self, ctx: &mut Ctx<'a>) -> StepOutcome {
        if ctx.args.no_lookup {
            return StepOutcome::Skipped(
                "names are handled by the caller, not looked up here".to_string(),
            );
        }
        if ctx.metadata.is_some() || ctx.args.cd_text {
            return StepOutcome::Skipped("the names come from the metadata given".to_string());
        }
        let Some(toc) = ctx.toc.clone() else {
            return StepOutcome::Skipped("no table of contents".to_string());
        };
        if let Some(id) = ctx.release_id.clone() {
            return pick_from_release(ctx, &id);
        }
        let out = album_path(&ctx.args.out, &ctx.tag);
        if out.exists() && !ctx.args.overwrite {
            ctx.metadata = Some(out.clone());
            return StepOutcome::Skipped(format!(
                "{} already exists and is used as it is (--overwrite looks the disc up again)",
                out.display()
            ));
        }
        let disc = match musicbrainz_cmd::disc_from_toc(toc) {
            Ok(d) => d,
            Err(e) => return StepOutcome::Skipped(format!("no MusicBrainz lookup: {e}")),
        };
        match ctx.args.pick {
            Some(pick) if pick.source == Source::Ctdb => pick_from_ctdb(ctx, &disc, pick.index),
            pick => pick_from_chain(ctx, &disc, pick.map(|p| p.index)),
        }
    }
}

/// `--release`: the release the person named, asked for once (or read from its saved answer) and
/// taken for this disc when its discs fit. A hand-edited album file is not replaced.
fn pick_from_release(ctx: &mut Ctx<'_>, release_id: &str) -> StepOutcome {
    let Some(toc) = ctx.toc.clone() else {
        return StepOutcome::Skipped("no table of contents".to_string());
    };
    let disc = match musicbrainz_cmd::disc_for_release(toc) {
        Ok(d) => d,
        Err(e) => return StepOutcome::Failed(format!("cannot use a release for this disc: {e}")),
    };
    let contact = match contact_for(&ctx.args) {
        Ok(c) => c,
        Err(e) => return StepOutcome::Failed(e.to_string()),
    };
    let mut sent = false;
    let fetch = &mut ctx.ports.mb_fetch;
    let found = names::lookup_release(
        &disc,
        &ctx.args.out,
        release_id,
        &contact,
        &mut |url, contact| {
            sent = true;
            announce_release(url);
            fetch(url, contact)
        },
    );
    if sent {
        ctx.requests.push(RequestEntry {
            host: Source::MusicBrainz.host().to_string(),
            purpose: "one release lookup".to_string(),
        });
    }
    // A release that cannot be used (wrong track count, unknown ID, a hand-edited album file in
    // the way) needs the person to name another or to move the file: exit code 2. Only a
    // MusicBrainz that could not be asked at all is a failure.
    let refused = |e: String| {
        StepOutcome::NeedsChoice(format!(
            "{e}. Nothing was written; name another release with --release."
        ))
    };
    match found {
        Err(e) if e.starts_with("could not ask MusicBrainz") => return StepOutcome::Failed(e),
        Err(e) => return refused(e),
        Ok(_) => {}
    }
    match names::choose_release(&disc, &ctx.tag, &ctx.args.out, release_id) {
        Ok((path, _)) => names_written(ctx, path, "the MusicBrainz release you named"),
        Err(e) => refused(e),
    }
}

fn announce_release(url: &str) {
    println!("Asking MusicBrainz for the release you named (one request):\n  {url}");
}

/// Ask CTDB (or read its saved answer), and note the request if one went out.
fn ask_ctdb(ctx: &mut Ctx<'_>, disc: &Disc, ask_again: bool) -> Result<Vec<Sourced>, String> {
    let mut sent = false;
    let fetch = &mut ctx.ports.ctdb_fetch;
    let result = names::ctdb_lookup(disc, &ctx.tag, &ctx.args.out, ask_again, &mut |url| {
        sent = true;
        announce(Source::Ctdb, url);
        fetch(url)
    });
    if sent {
        ctx.requests.push(RequestEntry {
            host: Source::Ctdb.host().to_string(),
            purpose: "one lookup of the disc's names".to_string(),
        });
    }
    result
}

/// Ask MusicBrainz (or read its saved answer), and note the request if one went out.
fn ask_musicbrainz(ctx: &mut Ctx<'_>, disc: &Disc) -> Result<names::Lookup, String> {
    let contact = contact_for(&ctx.args).map_err(|e| e.to_string())?;
    let mut sent = false;
    let fetch = &mut ctx.ports.mb_fetch;
    let result = names::lookup_again(
        disc,
        &ctx.args.out,
        ctx.args.overwrite,
        &contact,
        &mut |url, contact| {
            sent = true;
            announce(Source::MusicBrainz, url);
            fetch(url, contact)
        },
    );
    if sent {
        ctx.requests.push(RequestEntry {
            host: Source::MusicBrainz.host().to_string(),
            purpose: "one disc-ID lookup".to_string(),
        });
    }
    result
}

fn announce(source: Source, url: &str) {
    println!(
        "Asking {} about this disc (one request):\n  {url}",
        source.label()
    );
}

fn names_written(ctx: &mut Ctx<'_>, path: PathBuf, from: &str) -> StepOutcome {
    let detail = format!(
        "wrote {}; it is a draft built from {from} data, not checked against the disc",
        path.display()
    );
    ctx.metadata = Some(path.clone());
    done(detail, vec![name_of(&path)])
}

fn ctdb_choice(list: &[Sourced], why: &str) -> StepOutcome {
    let why = if why.is_empty() {
        String::new()
    } else {
        format!("{why}\n")
    };
    StepOutcome::NeedsChoice(format!(
        "{why}{}Nothing was written: names from CTDB are never taken by themselves. Choose with \
         --pick ctdb:N and run again; the saved answer is reused, so no second request is sent.",
        render_sourced(list)
    ))
}

/// `--pick ctdb:N`: take it from a list an earlier run showed; without one, show the list.
fn pick_from_ctdb(ctx: &mut Ctx<'_>, disc: &Disc, index: usize) -> StepOutcome {
    if names::has_ctdb_answer(&ctx.args.out, &ctx.tag) {
        let overwrite = ctx.args.overwrite;
        return match names::choose_ctdb(disc, &ctx.tag, &ctx.args.out, index, overwrite) {
            Ok((path, _)) => names_written(ctx, path, "CTDB"),
            Err(e) => StepOutcome::Failed(e),
        };
    }
    match ask_ctdb(ctx, disc, false) {
        Ok(list) if !list.is_empty() => ctdb_choice(&list, ""),
        Ok(_) => StepOutcome::Skipped(
            "CTDB names no release for this disc; continuing without names".to_string(),
        ),
        Err(e) => StepOutcome::Failed(e),
    }
}

/// MusicBrainz first, then CTDB. A MusicBrainz release is taken when it is the only one or was
/// picked; a CTDB list is only shown.
fn pick_from_chain(ctx: &mut Ctx<'_>, disc: &Disc, pick: Option<usize>) -> StepOutcome {
    enum Listed {
        MusicBrainz(Vec<musicbrainz::Candidate>),
        Ctdb(Vec<Sourced>),
    }
    let chain = lookup_chain(&ORDER, &mut |source| {
        // Each source answers with one list, wrapped so that the chain can tell it is empty.
        let found = match source {
            Source::MusicBrainz => Listed::MusicBrainz(ask_musicbrainz(ctx, disc)?.candidates),
            Source::Ctdb => Listed::Ctdb(ask_ctdb(ctx, disc, ctx.args.overwrite)?),
        };
        let empty = match &found {
            Listed::MusicBrainz(list) => list.is_empty(),
            Listed::Ctdb(list) => list.is_empty(),
        };
        Ok(if empty { Vec::new() } else { vec![found] })
    });
    let why = chain.reasons();
    let outage = chain.is_outage();
    let Some((_, mut found)) = chain.found else {
        return if outage {
            StepOutcome::Failed(why)
        } else {
            StepOutcome::Skipped(format!(
                "no release is listed for this disc; continuing without names\n{why}"
            ))
        };
    };
    match found.remove(0) {
        Listed::Ctdb(list) => ctdb_choice(&list, &why),
        Listed::MusicBrainz(list) => {
            let index = match (pick, list.len()) {
                (Some(n), _) => n,
                (None, 1) => 1,
                (None, len) => {
                    return StepOutcome::NeedsChoice(format!(
                        "{}{len} releases match. Nothing was written. Choose with --pick N and \
                         run again; the saved answer is reused, so no second request is sent.",
                        musicbrainz_cmd::render_candidates(&list)
                    ))
                }
            };
            let overwrite = ctx.args.overwrite;
            match names::choose_over(disc, &ctx.tag, &ctx.args.out, index, overwrite) {
                Ok((path, _)) => names_written(ctx, path, "MusicBrainz"),
                Err(e) => StepOutcome::Failed(e),
            }
        }
    }
}

fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

impl<'a> Step<Ctx<'a>> for CoverStep {
    fn name(&self) -> &'static str {
        "cover"
    }
    /// A cover already stored for the disc is used without any request, so the step runs
    /// offline too and checks `--online` itself before asking.
    fn needs_network(&self) -> bool {
        false
    }
    fn run(&mut self, ctx: &mut Ctx<'a>) -> StepOutcome {
        if ctx.args.no_cover {
            return StepOutcome::Skipped("--no-cover".to_string());
        }
        let stored = stored_cover(&ctx.disc_folder(), &ctx.tag);
        let may_ask = ctx.args.online && ctx.metadata.is_some();
        if let Some(path) = stored.filter(|_| !(ctx.args.overwrite && may_ask)) {
            let why = already_there(&path);
            ctx.cover = Some(path);
            return StepOutcome::Skipped(why);
        }
        if !ctx.args.online {
            return StepOutcome::Skipped(
                "sends network requests; run with --online to allow them".to_string(),
            );
        }
        let Some(metadata) = ctx.metadata.clone() else {
            return StepOutcome::Skipped("no metadata, so no release to ask about".to_string());
        };
        let folder = ctx.disc_folder();
        let result = fetch_cover_file(
            &metadata,
            &folder,
            &ctx.tag,
            ctx.args.contact.clone(),
            ctx.args.overwrite,
            &mut *ctx.ports.cover_fetch,
        );
        if result.sent {
            ctx.requests.push(RequestEntry {
                host: "coverartarchive.org".to_string(),
                purpose: "one front-cover lookup (its redirects to archive.org are followed)"
                    .to_string(),
            });
        }
        if let Some(path) = result.path {
            ctx.cover = Some(path);
        }
        result.outcome
    }
}

/// The picture already stored for the disc with this tag in `folder`.
pub fn stored_cover(folder: &Path, tag: &str) -> Option<PathBuf> {
    [false, true]
        .into_iter()
        .map(|png| cover_path(folder, tag, png))
        .find(|p| p.exists())
}

fn already_there(path: &Path) -> String {
    format!("{} already exists and is used as it is", path.display())
}

/// What getting the front cover for a disc came to.
pub struct CoverFile {
    /// The step's words: `Done` (saved), `Skipped` (already there, or the Cover Art Archive has
    /// none, or the release has no ID) or `Failed`.
    pub outcome: StepOutcome,
    /// Whether a request was sent to the Cover Art Archive.
    pub sent: bool,
    /// The picture's file when there is one now (saved just now or already there).
    pub path: Option<PathBuf>,
}

/// Fetch the front cover of the release named in `metadata` into the disc's folder, unless one is
/// already there (then it is used as it is, and no request is sent). The same code serves the
/// rip's cover step and the window's separate cover lookup, so both say the same things and leave
/// the same file.
pub fn fetch_cover_file(
    metadata: &Path,
    folder: &Path,
    tag: &str,
    contact: Option<String>,
    overwrite: bool,
    ask: &mut dyn FnMut(&str, &Contact) -> Result<Outcome, String>,
) -> CoverFile {
    if let Some(existing) = stored_cover(folder, tag).filter(|_| !overwrite) {
        return CoverFile {
            outcome: StepOutcome::Skipped(already_there(&existing)),
            sent: false,
            path: Some(existing),
        };
    }
    let out = cover_path(folder, tag, false);
    let args = FetchArgs {
        metadata: metadata.to_path_buf(),
        contact,
        size: Size::P500,
        out: out.clone(),
        overwrite,
    };
    let mut sent = false;
    let mut arrived = None;
    let result = cover_cmd::fetch(&args, &mut |url, contact| {
        sent = true;
        let answer = ask(url, contact);
        // A picture the person gave while the answer was on its way is theirs to keep.
        if !overwrite {
            arrived = stored_cover(folder, tag);
        }
        match arrived {
            Some(_) => Err("a cover was saved meanwhile".to_string()),
            None => answer,
        }
    });
    if let Some(existing) = arrived {
        return CoverFile {
            outcome: StepOutcome::Skipped(already_there(&existing)),
            sent,
            path: Some(existing),
        };
    }
    let (outcome, path) = match result {
        // A release without a MusicBrainz ID in the file is not an error for the run.
        Err(Failure::Usage(m)) if m.contains("musicbrainz_release_id") => (
            StepOutcome::Skipped("the metadata has no MusicBrainz release ID".to_string()),
            None,
        ),
        Err(e) => (StepOutcome::Failed(e.to_string()), None),
        Ok(_) if !out.exists() => (
            StepOutcome::Skipped("the Cover Art Archive has no front cover".to_string()),
            None,
        ),
        Ok(_) => {
            // The picture keeps the extension of what it is.
            let mut final_path = out.clone();
            if fs::read(&out).is_ok_and(|b| is_png(&b)) {
                let png = cover_path(folder, tag, true);
                if fs::rename(&out, &png).is_ok() {
                    final_path = png;
                }
            }
            let progressive = fs::read(&final_path)
                .ok()
                .and_then(|b| cover_art::check_image(&b).ok())
                .is_some_and(|i| i.progressive);
            let outcome = done(
                format!(
                    "saved {}; it is someone's artwork for the release you chose, not a check of \
                     your disc{}",
                    final_path.display(),
                    if progressive {
                        format!("; note: {}", cover_art::PROGRESSIVE_JPEG_NOTE)
                    } else {
                        String::new()
                    }
                ),
                vec![name_of(&final_path)],
            );
            (outcome, Some(final_path))
        }
    };
    CoverFile {
        outcome,
        sent,
        path,
    }
}

impl<'a> Step<Ctx<'a>> for ScanStep {
    fn name(&self) -> &'static str {
        "subchannel"
    }
    fn needs_network(&self) -> bool {
        false
    }
    fn run(&mut self, ctx: &mut Ctx<'a>) -> StepOutcome {
        if ctx.args.no_subchannel {
            return StepOutcome::Skipped("--no-subchannel".to_string());
        }
        let Some(toc) = ctx.toc.clone() else {
            return StepOutcome::Skipped("no table of contents".to_string());
        };
        let path = scan_path(&ctx.disc_folder(), &ctx.tag);
        if path.exists() && !ctx.args.overwrite {
            return match crate::subchannel_cmd::load_scan(&path, &toc) {
                Ok(_) => {
                    ctx.scan = Some(path.clone());
                    StepOutcome::Skipped(format!(
                        "{} already exists, is valid for this disc and is used as it is",
                        path.display()
                    ))
                }
                Err(e) => StepOutcome::Failed(format!(
                    "{} exists but is not usable for this disc ({e}); use --overwrite to scan \
                     again",
                    path.display()
                )),
            };
        }
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            if let Err(e) = fs::create_dir_all(parent) {
                return StepOutcome::Failed(format!("cannot create {}: {e}", parent.display()));
            }
        }
        match (ctx.ports.scan)(&toc, &path, ctx.args.overwrite) {
            Ok(_) if path.exists() => {
                ctx.scan = Some(path.clone());
                done(
                    "scanned the Q sub-channel (what the disc advertises, not compared with any \
                     database)"
                        .to_string(),
                    vec![name_of(&path)],
                )
            }
            Ok(_) => StepOutcome::Skipped("the scan produced no file".to_string()),
            // A scan that cannot be had is not a reason to stop: the rip is the point.
            Err(e) => StepOutcome::Skipped(format!("no scan: {e}; continuing without it")),
        }
    }
}

impl<'a> Step<Ctx<'a>> for RipStep {
    fn name(&self) -> &'static str {
        "rip"
    }
    fn needs_network(&self) -> bool {
        false
    }
    fn run(&mut self, ctx: &mut Ctx<'a>) -> StepOutcome {
        let has_names = ctx.metadata.is_some() || ctx.args.cd_text;
        let args = RipArgs {
            track: 0,
            out_dir: ctx.args.out.clone(),
            overwrite: ctx.args.overwrite,
            offset: ctx.offset,
            max_reads: ctx.args.max_reads,
            media: None,
            flac: Some(FlacArgs {
                level: ctx.args.flac_level,
                delete_pcm: false,
            }),
            entry: ctx.args.accuraterip_entry.clone(),
            ctdb_response: ctx.args.ctdb_response.clone(),
            ctdb_lookup: false,
            ctdb_downloaded: false,
            ctdb_note: None,
            metadata: ctx.metadata.clone(),
            cd_text: ctx.args.cd_text && ctx.metadata.is_none(),
            flat_layout: false,
            disc_dir: ctx.disc_dir(),
            cue: has_names && !ctx.args.no_cue,
            cover: ctx.cover.clone(),
            subchannel: ctx.scan.clone(),
        };
        match (ctx.ports.rip)(&args) {
            Ok(r) if r.tracks.is_empty() => StepOutcome::Failed("no track was ripped".to_string()),
            Ok(r) => {
                let detail = format!(
                    "{} tracks written (run {}, exit code {})",
                    r.tracks.len(),
                    r.run_status,
                    r.exit_code
                );
                let files = r.files.clone();
                ctx.rip = Some(r);
                done(detail, files)
            }
            // Output that already exists is the owner's call, never replaced silently.
            Err(Failure::Usage(m)) if m.contains("already exists") && !ctx.args.overwrite => {
                StepOutcome::NeedsChoice(format!(
                    "{m}. Nothing was ripped; use --overwrite to replace the existing output."
                ))
            }
            Err(e) => StepOutcome::Failed(e.to_string()),
        }
    }
}

fn steps<'a>() -> Vec<Box<dyn Step<Ctx<'a>>>> {
    vec![
        Box::new(DiscStep),
        Box::new(LookupStep),
        Box::new(CoverStep),
        Box::new(ScanStep),
        Box::new(RipStep),
    ]
}

// ---- the plan, and the run ----

/// What `--dry-run` prints: the steps, the files they would write and the requests they would
/// send. Only the table of contents has been read.
pub fn plan_text(args: &AutoArgs, toc: &Toc) -> String {
    let audio = toc.audio_tracks().count();
    let tag = disc_tag(toc);
    // Where everything made for this disc goes: known once the names are, else a folder named by
    // the disc's id; with names still to be looked up, only its shape can be said.
    let names_known = args.metadata.is_some() || album_path(&args.out, &tag).exists();
    let folder = if args.cd_text && args.metadata.is_none() {
        args.out.display().to_string()
    } else if names_known || !args.online || args.no_lookup {
        disc_dir(&args.out, &tag, args.metadata.as_deref())
            .display()
            .to_string()
    } else {
        format!(
            "{}{sep}<artist>{sep}<year> - <album> (made once the names are chosen)",
            args.out.display(),
            sep = std::path::MAIN_SEPARATOR
        )
    };
    let in_folder = |file: String| format!("{folder}{}{file}", std::path::MAIN_SEPARATOR);
    let mut t = format!(
        "Plan for a disc with {audio} audio tracks (nothing but the table of contents was read):\n"
    );
    t.push_str("1. disc: check the table of contents (an offset is applied only with --offset)\n");
    if args.metadata.is_some() || args.cd_text {
        t.push_str("2. musicbrainz: not needed, the names come from the metadata given\n");
    } else if let (true, Some(text)) = (args.online, args.release.as_deref()) {
        let id = musicbrainz::release_id_from_address(text)
            .unwrap_or_else(|e| format!("(refused: {e})"));
        t.push_str(&format!(
            "2. musicbrainz: ONE request to musicbrainz.org for the release you named ({id}); nothing about the disc is sent; writes {} if its discs fit this one\n",
            album_path(&args.out, &disc_tag(toc)).display()
        ));
    } else if args.online {
        t.push_str(&format!(
            "2. musicbrainz: ONE request to musicbrainz.org (the disc ID); writes {} and a saved answer. \
             If it cannot name the disc, ONE request to db.cue.tools (the table of contents)\n",
            album_path(&args.out, &disc_tag(toc)).display()
        ));
    } else {
        t.push_str("2. musicbrainz: skipped, needs --online (the files get plain trackNN names, no CUE sheet)\n");
    }
    if args.no_cover {
        t.push_str("3. cover: skipped (--no-cover)\n");
    } else if args.online {
        t.push_str(&format!(
            "3. cover: ONE lookup at coverartarchive.org (redirects to archive.org); writes {}\n",
            in_folder(format!("cover-{tag}.jpg"))
        ));
    } else {
        t.push_str("3. cover: skipped, needs --online\n");
    }
    if args.no_subchannel {
        t.push_str("4. subchannel: skipped (--no-subchannel)\n");
    } else {
        t.push_str(&format!(
            "4. subchannel: read the Q sub-channel (about 200 reads); writes {}\n",
            in_folder(format!("subchannel-scan-{tag}.json"))
        ));
    }
    t.push_str(&format!(
        "5. rip: every audio track, secure, to FLAC level {} into {}{}\n",
        args.flac_level,
        folder,
        if args.no_cue {
            ""
        } else {
            ", with a CUE sheet when names are known"
        }
    ));
    t.push_str("then: a disc summary (disc-summary.json and .md) in that folder.\n");
    t
}

/// The result of an `auto` run.
pub struct AutoOutcome {
    pub text: String,
    pub exit_code: u8,
    /// The disc summary, when tracks were ripped, and the file it was written to.
    pub summary: Option<DiscSummary>,
    pub summary_path: Option<PathBuf>,
    /// Why the run stopped early (a choice is needed, or a step failed), in the step's words.
    pub end_message: Option<String>,
    /// The tracks that were tried and did not come out (given up on for time, sectors that could
    /// not be read, a FLAC file that failed its check, an error), or were never started because
    /// the disc's time ran out, each with why. Empty when every track came out.
    pub failed: Vec<FailedTrack>,
}

fn track_summary_exit(ctx: &Ctx<'_>) -> u8 {
    ctx.rip.as_ref().map_or(0, |r| r.exit_code)
}

fn write_new_file(path: &Path, text: &str, overwrite: bool) -> Result<(), String> {
    let result = if overwrite {
        fs::write(path, text)
    } else {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut f| f.write_all(text.as_bytes()))
    };
    result.map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Run the whole thing with the given ports.
/// The release ID of `--release`, with the options it cannot be used without or beside checked.
/// A refusal is a usage error, found before the drive is opened or anything is sent.
fn checked_release(args: &AutoArgs) -> Result<Option<String>, Failure> {
    match args.release.as_deref() {
        None => Ok(None),
        Some(_) if !args.online => Err(Failure::Usage(
            "--release asks musicbrainz.org, so it needs --online. Nothing was read or sent."
                .to_string(),
        )),
        Some(_) if args.metadata.is_some() || args.cd_text => Err(Failure::Usage(
            "--release names the disc, so it cannot be combined with --metadata or --cd-text. Nothing was read or sent."
                .to_string(),
        )),
        Some(text) => musicbrainz::release_id_from_address(text)
            .map(Some)
            .map_err(|e| Failure::Usage(format!("--release: {e}. Nothing was read or sent."))),
    }
}

pub fn run_with(args: AutoArgs, ports: Ports<'_>) -> Result<AutoOutcome, Failure> {
    // Checked before the drive is touched.
    if args.online {
        contact_for(&args)?;
    }
    let release_id = checked_release(&args)?;
    let mut ctx = Ctx {
        args,
        ports,
        release_id,
        toc: None,
        metadata: None,
        cover: None,
        scan: None,
        offset: None,
        offset_validated: false,
        tag: String::new(),
        rip: None,
        requests: Vec::new(),
    };
    ctx.metadata = ctx.args.metadata.clone();

    if ctx.args.dry_run {
        let toc = (ctx.ports.read_toc)()?;
        return Ok(AutoOutcome {
            text: plan_text(&ctx.args, &toc),
            exit_code: 0,
            summary: None,
            summary_path: None,
            end_message: None,
            failed: Vec::new(),
        });
    }

    let online = ctx.args.online;
    let events = ctx.ports.events.clone();
    let report = run_steps_observed(steps(), &mut ctx, online, &mut |name, state, detail| {
        events(&Event::Step {
            name: name.to_string(),
            state: state.to_string(),
            detail: detail.to_string(),
        });
    });
    let mut text = String::new();
    for s in &report.steps {
        text.push_str(&format!("[{}] {}: {}\n", s.outcome, s.name, s.detail));
    }

    let expected = ctx.toc.as_ref().map_or(0, |t| t.audio_tracks().count());
    let mut summary_out = None;
    let mut summary_path = None;
    if let Some(rip) = ctx.rip.clone() {
        let summary = DiscSummary::build(SummaryInput {
            tool_name: ctx.ports.tool_name.clone(),
            tool_version: ctx.ports.tool_version.clone(),
            generated_utc: ctx.ports.generated_utc.clone(),
            drive: ctx.ports.drive_label.clone(),
            offset_validated: ctx.offset_validated,
            audio_tracks_expected: expected,
            run_status: rip.run_status.clone(),
            tracks: rip.tracks.clone(),
            steps: report.steps.clone(),
            requests: ctx.requests.clone(),
        });
        text.push_str(&format!("\nDisc state: {}\n", summary.state_text));
        if !rip.failed.is_empty() {
            text.push_str("\nTracks that failed:\n");
            for f in &rip.failed {
                text.push_str(&format!("  Track {}: {}\n", f.number, f.reason));
            }
        }
        let dir = rip
            .album_dir
            .clone()
            .unwrap_or_else(|| ctx.args.out.clone());
        let json = dir.join("disc-summary.json");
        let md = dir.join("disc-summary.md");
        let written = write_new_file(&json, &summary.to_json(), ctx.args.overwrite)
            .and_then(|()| write_new_file(&md, &summary.to_markdown(), ctx.args.overwrite));
        match written {
            Ok(()) => {
                text.push_str(&format!("Summary: {}\n", json.display()));
                summary_path = Some(json.clone());
            }
            Err(e) => text.push_str(&format!("The summary was not written: {e}\n")),
        }
        summary_out = Some(summary);
    } else {
        text.push_str("\nNo track was ripped, so no disc summary was written.\n");
    }

    let end_message = match &report.end {
        workflow::End::NeedsChoice { message, .. } | workflow::End::Failed { message, .. } => {
            Some(message.clone())
        }
        workflow::End::Completed => None,
    };
    let exit_code = match report.exit_code() {
        0 => track_summary_exit(&ctx),
        code => code,
    };
    Ok(AutoOutcome {
        text,
        exit_code,
        summary: summary_out,
        summary_path,
        end_message,
        failed: ctx.rip.as_ref().map_or_else(Vec::new, |r| r.failed.clone()),
    })
}

// ---- the real drive and network ----

fn rip_summary(all: &crate::rip_cmd::AllOutcome) -> RipSummary {
    let tracks = all
        .ripped
        .iter()
        .map(|(number, o)| {
            let log = &o.log;
            TrackEntry {
                number: *number,
                status: log.result.status.clone(),
                flac_ok: log.flac.as_ref().is_some_and(|f| f.decode_back == "passed"),
                database_match: log
                    .accuraterip
                    .as_ref()
                    .is_some_and(|a| a.result.starts_with("matched"))
                    || log.ctdb.as_ref().is_some_and(|c| c.result == "matched"),
                file: log
                    .flac
                    .as_ref()
                    .map_or_else(|| name_of(&o.pcm), |f| name_of(Path::new(&f.file))),
            }
        })
        .collect();
    let statuses: Vec<&str> = all
        .ripped
        .iter()
        .map(|(_, o)| o.log.run_status.as_str())
        .collect();
    let run_status = ["cancelled", "output_failed", "timed_out"]
        .into_iter()
        .find(|s| statuses.contains(s))
        .unwrap_or("completed");
    let mut files = Vec::new();
    for (_, o) in &all.ripped {
        files.push(name_of(&o.json));
    }
    RipSummary {
        exit_code: all.exit_code,
        run_status: run_status.to_string(),
        tracks,
        files,
        album_dir: all
            .ripped
            .first()
            .and_then(|(_, o)| o.json.parent().map(Path::to_path_buf)),
        failed: all.failed.clone(),
    }
}

/// `discovery auto`: the real drive, the real network (only with `--online`). Progress goes to
/// the terminal and Ctrl-C stops the rip cleanly.
pub fn run_auto(drive: char, args: AutoArgs) -> Result<AutoOutcome, Failure> {
    let cancel = mmc_transport::CancelToken::new();
    if let Err(e) = mmc_transport::cancel_on_ctrl_c(&cancel) {
        eprintln!("warning: Ctrl-C will not stop the rip cleanly: {e}");
    }
    run_auto_with(drive, args, crate::events::text_sink(), &cancel, true)
}

/// `auto` with the events and the cancel token supplied by the caller. `print_report` prints the
/// whole-disc rip's own report, as the command line does; a window passes `false`.
pub fn run_auto_with(
    drive: char,
    args: AutoArgs,
    events: EventSink,
    cancel: &mmc_transport::CancelToken,
    print_report: bool,
) -> Result<AutoOutcome, Failure> {
    use std::time::{SystemTime, UNIX_EPOCH};

    use cover_art_fetch::{fetch_front, Limits};
    use drive_characterization::format_utc;
    use drive_discovery::{probe_toc, read_inquiry};
    use mmc_transport::SptiTransport;
    use musicbrainz_fetch::{fetch_lookup, FetchLimits};

    if args.online {
        contact_for(&args)?;
    }
    checked_release(&args)?;
    let transport = SptiTransport::open(drive).map_err(|e| Failure::Device(e.to_string()))?;
    let identity = read_inquiry(&transport, cancel)
        .ok()
        .map(|i| (i.vendor, i.product, i.revision));
    let label = identity
        .as_ref()
        .map_or_else(|| format!("{drive}:"), |(v, p, r)| format!("{v} {p} {r}"));
    let tool = crate::report_cmd::tool_info();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let rip_events = events.clone();
    let delete_pcm = args.delete_pcm_when_done;
    let ports = Ports {
        read_toc: Box::new(|| {
            let info = probe_toc(&transport, cancel);
            info.toc.value.ok_or_else(|| {
                Failure::Device(format!(
                    "cannot read the table of contents: {}",
                    info.toc.source
                ))
            })
        }),
        identity,
        mb_fetch: Box::new(|url, contact| {
            names::unknown_disc_is_no_releases(fetch_lookup(url, contact, &FetchLimits::default()))
        }),
        ctdb_fetch: Box::new(|url| {
            let limits = ctdb_fetch::FetchLimits {
                timeout: std::time::Duration::from_secs(20),
                ..Default::default()
            };
            ctdb_fetch::fetch_lookup(url, &limits).map_err(|e| e.to_string())
        }),
        cover_fetch: Box::new(|url, contact| {
            fetch_front(url, contact, &Limits::default()).map_err(|e| e.to_string())
        }),
        scan: Box::new(|toc, path, overwrite| {
            crate::subchannel_cmd::scan_and_save(&transport, cancel, toc, Some(path), overwrite)
        }),
        rip: Box::new(|a| {
            let mut all = crate::rip_cmd::run_all_with(drive, a, rip_events.clone(), cancel)?;
            let pcm_note = if delete_pcm {
                crate::rip_cmd::delete_pcm_after_album(&mut all)
            } else {
                None
            };
            if print_report {
                print!("{}", crate::rip_cmd::render_all(&all));
                if let Some(note) = pcm_note {
                    println!("{note}");
                }
            }
            Ok(rip_summary(&all))
        }),
        events,
        generated_utc: format_utc(now),
        tool_name: tool.name,
        tool_version: tool.version,
        drive_label: label,
    };
    run_with(args, ports)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicU32, Ordering};

    use drive_discovery::parse_toc;
    use workflow::parse_summary;

    use super::*;

    const FIXTURE: &str = include_str!("../../musicbrainz/tests/fixtures/synthetic-answer.json");
    const FIXTURE_ID: &str = "TpR_G7JiCujOrukJb2G0ZszWBbE-";
    const CONTACT: &str = "Test User, https://example.org/test";

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn scratch() -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("flacripper-auto-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn toc() -> Toc {
        let tracks = [(1u8, 0u8, 33u32), (2, 0, 119_773), (3, 0, 171_105)];
        let len = 2 + 8 * (tracks.len() + 1);
        let mut out = vec![(len >> 8) as u8, len as u8, 1, 3];
        for (number, control, lba) in tracks {
            out.extend([0, 0x10 | control, number, 0]);
            out.extend(lba.to_be_bytes());
        }
        out.extend([0, 0x10, 0xAA, 0]);
        out.extend(200_000u32.to_be_bytes());
        parse_toc(&out).unwrap()
    }

    fn tag() -> String {
        disc_tag(&toc())
    }

    /// The saved-answer fixture, made for the disc ID of the test table of contents.
    fn answer() -> String {
        let id = musicbrainz::musicbrainz_id(&toc()).unwrap();
        FIXTURE.replace(FIXTURE_ID, &id)
    }

    fn args(out: &Path) -> AutoArgs {
        AutoArgs {
            out: out.to_path_buf(),
            overwrite: false,
            online: false,
            contact: None,
            metadata: None,
            cd_text: false,
            pick: None,
            release: None,
            no_cover: false,
            no_subchannel: false,
            no_cue: false,
            dry_run: false,
            offset: None,
            max_reads: 8,
            flac_level: 8,
            accuraterip_entry: None,
            ctdb_response: None,
            no_lookup: false,
            delete_pcm_when_done: false,
        }
    }

    #[derive(Default)]
    struct Spy {
        toc_reads: Cell<u32>,
        mb_requests: Cell<u32>,
        cover_requests: Cell<u32>,
        scans: Cell<u32>,
        rips: Cell<u32>,
        ctdb_requests: Cell<u32>,
        rip_args: RefCell<Option<RipArgs>>,
    }

    #[derive(Default)]
    struct Fakes {
        rip_result: Option<Result<RipSummary, Failure>>,
        scan_fails: bool,
        mb_answer: Option<String>,
        ctdb_answer: Option<String>,
        cover: Option<Outcome>,
    }

    /// A finished rip. Like the real one, it puts the disc's files in the folder it was given.
    fn good_rip(out: &Path, disc_dir: Option<PathBuf>) -> RipSummary {
        let dir = disc_dir.unwrap_or_else(|| out.join("Band").join("2020 - Album"));
        fs::create_dir_all(&dir).unwrap();
        RipSummary {
            exit_code: 0,
            run_status: "completed".to_string(),
            tracks: (1..=3)
                .map(|n| TrackEntry {
                    number: n,
                    status: "secure".to_string(),
                    flac_ok: true,
                    database_match: false,
                    file: format!("0{n} - T.flac"),
                })
                .collect(),
            files: vec!["track01.rip.json".to_string()],
            album_dir: Some(dir),
            failed: Vec::new(),
        }
    }

    fn ports<'a>(spy: &'a Spy, out: &'a Path, fakes: Fakes) -> Ports<'a> {
        let Fakes {
            rip_result,
            scan_fails,
            mb_answer,
            ctdb_answer,
            cover,
        } = fakes;
        let mut rip_result = rip_result;
        let mut cover = cover;
        Ports {
            read_toc: Box::new(move || {
                spy.toc_reads.set(spy.toc_reads.get() + 1);
                Ok(toc())
            }),
            identity: Some((
                "hp HLDS".to_string(),
                "DVDROM DUD1N".to_string(),
                "MDM2".to_string(),
            )),
            mb_fetch: Box::new(move |_, _| {
                spy.mb_requests.set(spy.mb_requests.get() + 1);
                mb_answer
                    .clone()
                    .ok_or_else(|| "no network in this test".to_string())
            }),
            ctdb_fetch: Box::new(move |_| {
                spy.ctdb_requests.set(spy.ctdb_requests.get() + 1);
                ctdb_answer
                    .clone()
                    .ok_or_else(|| "no network in this test".to_string())
            }),
            cover_fetch: Box::new(move |_, _| {
                spy.cover_requests.set(spy.cover_requests.get() + 1);
                cover
                    .take()
                    .ok_or_else(|| "no network in this test".to_string())
            }),
            scan: Box::new(move |_, path, _| {
                spy.scans.set(spy.scans.get() + 1);
                if scan_fails {
                    return Err(Failure::Device("the drive cannot return Q".to_string()));
                }
                fs::write(path, "{}").unwrap();
                Ok(String::new())
            }),
            rip: Box::new(move |a| {
                spy.rips.set(spy.rips.get() + 1);
                *spy.rip_args.borrow_mut() = Some(a.clone());
                rip_result
                    .take()
                    .unwrap_or_else(|| Ok(good_rip(out, a.disc_dir.clone())))
            }),
            events: crate::events::discard_sink(),
            generated_utc: "2026-11-04T10:00:00Z".to_string(),
            tool_name: "discovery".to_string(),
            tool_version: "0.1.0".to_string(),
            drive_label: "hp HLDS DVDROM DUD1N MDM2".to_string(),
        }
    }

    fn musicbrainz_pick(index: usize) -> Pick {
        Pick {
            source: Source::MusicBrainz,
            index,
        }
    }

    const CTDB_NAMES: &str = r#"<ctdb><metadata source="discogs" id="1" album="From CTDB"
        artist="Band"><track name="A"/><track name="B"/><track name="C"/></metadata></ctdb>"#;

    fn online(dir: &Path, pick: Option<&str>) -> AutoArgs {
        AutoArgs {
            online: true,
            pick: pick.map(|p| p.parse().unwrap()),
            no_cover: true,
            ..args(dir)
        }
    }

    fn with_ctdb() -> Fakes {
        Fakes {
            ctdb_answer: Some(CTDB_NAMES.to_string()),
            ..Fakes::default()
        }
    }

    fn hosts(out: &AutoOutcome) -> String {
        out.end_message.clone().unwrap_or_default() + &out.text
    }

    #[test]
    fn when_musicbrainz_fails_ctdbs_list_is_shown_and_nothing_is_taken() {
        let dir = scratch();
        let spy = Spy::default();
        let out = run_with(online(&dir, None), ports(&spy, &dir, with_ctdb())).unwrap();
        assert_eq!(out.exit_code, 2, "{}", out.text);
        let said = hosts(&out);
        assert!(said.contains("ctdb:1. Band - From CTDB"), "{said}");
        assert!(said.contains("from CTDB (Discogs)"), "{said}");
        assert!(said.contains("MusicBrainz: could not ask"), "{said}");
        assert_eq!((spy.mb_requests.get(), spy.ctdb_requests.get()), (1, 1));
        assert_eq!(spy.rips.get(), 0);
        assert!(!album_path(&dir, &disc_tag(&toc())).exists());
    }

    #[test]
    fn a_ctdb_pick_takes_the_shown_release_without_asking_again() {
        let dir = scratch();
        let spy = Spy::default();
        run_with(online(&dir, None), ports(&spy, &dir, with_ctdb())).unwrap();
        let out = run_with(
            online(&dir, Some("ctdb:1")),
            ports(&spy, &dir, Fakes::default()),
        )
        .unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        assert_eq!((spy.mb_requests.get(), spy.ctdb_requests.get()), (1, 1));
        assert_eq!(spy.rips.get(), 1);
        let written = fs::read_to_string(album_path(&dir, &disc_tag(&toc()))).unwrap();
        assert!(written.contains("From CTDB"), "{written}");
    }

    #[test]
    fn a_ctdb_pick_of_a_list_nobody_saw_only_shows_it() {
        let dir = scratch();
        let spy = Spy::default();
        let out = run_with(online(&dir, Some("ctdb:1")), ports(&spy, &dir, with_ctdb())).unwrap();
        assert_eq!(out.exit_code, 2, "{}", out.text);
        assert_eq!((spy.mb_requests.get(), spy.ctdb_requests.get()), (0, 1));
        assert_eq!(spy.rips.get(), 0);
    }

    const NAMES_NOTHING: &str = "<ctdb><entry /></ctdb>";

    const RELEASE_ID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const RELEASE_ANSWER: &str = r#"{"id":"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa","title":"Named By You",
        "artist-credit":[{"name":"Some Band","artist":{"name":"Some Band"}}],
        "media":[{"format":"CD","tracks":[{"title":"One"},{"title":"Two"},{"title":"Three"}]}]}"#;

    fn named(dir: &Path, text: &str) -> AutoArgs {
        AutoArgs {
            release: Some(text.to_string()),
            ..online(dir, None)
        }
    }

    fn with_release() -> Fakes {
        Fakes {
            mb_answer: Some(RELEASE_ANSWER.to_string()),
            ..Fakes::default()
        }
    }

    #[test]
    fn a_named_release_is_asked_for_once_and_taken_without_the_disc_lookup() {
        let dir = scratch();
        let spy = Spy::default();
        let address = format!("https://musicbrainz.org/release/{RELEASE_ID}");
        let out = run_with(named(&dir, &address), ports(&spy, &dir, with_release())).unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        assert_eq!((spy.mb_requests.get(), spy.ctdb_requests.get()), (1, 0));
        let written = fs::read_to_string(album_path(&dir, &disc_tag(&toc()))).unwrap();
        assert!(written.contains("Named By You"), "{written}");
        let summary = out.summary.expect("a summary");
        let sent = format!("{:?}", summary.requests);
        assert!(
            sent.contains("musicbrainz.org") && sent.contains("release"),
            "{sent}"
        );
    }

    #[test]
    fn a_named_release_that_was_already_saved_sends_nothing() {
        let dir = scratch();
        fs::write(
            dir.join(format!("musicbrainz-release-{RELEASE_ID}.json")),
            RELEASE_ANSWER,
        )
        .unwrap();
        let spy = Spy::default();
        let out = run_with(named(&dir, RELEASE_ID), ports(&spy, &dir, Fakes::default())).unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        assert_eq!(spy.mb_requests.get(), 0);
    }

    #[test]
    fn a_bad_address_is_refused_before_the_drive_is_touched() {
        for bad in [
            "https://example.org/release/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "https://musicbrainz.org/release-group/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            "not an address",
        ] {
            let dir = scratch();
            let spy = Spy::default();
            let err = run_with(named(&dir, bad), ports(&spy, &dir, with_release()))
                .err()
                .expect("refused");
            assert!(matches!(err, Failure::Usage(_)), "{bad}: {err}");
            assert_eq!(crate::read_test::exit_code(&err), 2);
            assert_eq!(
                (spy.toc_reads.get(), spy.mb_requests.get()),
                (0, 0),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_named_release_needs_online() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            online: false,
            ..named(&dir, RELEASE_ID)
        };
        let err = run_with(a, ports(&spy, &dir, with_release()))
            .err()
            .expect("refused");
        assert!(err.to_string().contains("--online"), "{err}");
        assert_eq!(spy.toc_reads.get(), 0);
    }

    #[test]
    fn a_named_release_with_the_wrong_track_count_is_refused_and_nothing_is_written() {
        let dir = scratch();
        let spy = Spy::default();
        let two = RELEASE_ANSWER.replace(r#",{"title":"Three"}"#, "");
        let fakes = Fakes {
            mb_answer: Some(two),
            ..Fakes::default()
        };
        let out = run_with(named(&dir, RELEASE_ID), ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(out.exit_code, 2, "{}", out.text);
        assert!(hosts(&out).contains("3 tracks"), "{}", hosts(&out));
        assert_eq!(spy.rips.get(), 0);
        assert!(!album_path(&dir, &disc_tag(&toc())).exists());
        assert!(!dir
            .join(format!("musicbrainz-release-{RELEASE_ID}.json"))
            .exists());
    }

    #[test]
    fn a_named_release_does_not_replace_an_album_file_edited_by_hand() {
        let dir = scratch();
        let path = album_path(&dir, &disc_tag(&toc()));
        fs::write(&path, "my own names").unwrap();
        let spy = Spy::default();
        let out = run_with(named(&dir, RELEASE_ID), ports(&spy, &dir, with_release())).unwrap();
        assert_eq!(out.exit_code, 2, "{}", out.text);
        assert_eq!(fs::read_to_string(&path).unwrap(), "my own names");
        assert_eq!(spy.rips.get(), 0);
    }

    #[test]
    fn the_plan_of_a_dry_run_names_the_release_request() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            dry_run: true,
            ..named(&dir, RELEASE_ID)
        };
        let out = run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
        assert!(
            out.text.contains("for the release you named"),
            "{}",
            out.text
        );
        assert_eq!(spy.mb_requests.get(), 0);
    }

    #[test]
    fn a_musicbrainz_outage_stops_the_run_even_when_ctdb_knows_nothing() {
        let dir = scratch();
        let spy = Spy::default();
        let fakes = Fakes {
            ctdb_answer: Some(NAMES_NOTHING.to_string()),
            ..Fakes::default()
        };
        let out = run_with(online(&dir, None), ports(&spy, &dir, fakes)).unwrap();
        assert_ne!(out.exit_code, 0, "{}", out.text);
        assert_eq!(spy.rips.get(), 0, "no rip into Unknown Album");
        assert!(hosts(&out).contains("could not ask MusicBrainz"));
    }

    #[test]
    fn a_ctdb_outage_does_not_stop_a_disc_musicbrainz_does_not_know() {
        let dir = scratch();
        let spy = Spy::default();
        let fakes = Fakes {
            mb_answer: Some(r#"{"releases":[]}"#.to_string()),
            ..Fakes::default()
        };
        let out = run_with(online(&dir, None), ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(spy.ctdb_requests.get(), 1);
        assert_eq!(spy.rips.get(), 1, "{}", out.text);
    }

    #[test]
    fn offline_neither_source_is_asked() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            online: false,
            ..online(&dir, None)
        };
        run_with(a, ports(&spy, &dir, with_ctdb())).unwrap();
        assert_eq!((spy.mb_requests.get(), spy.ctdb_requests.get()), (0, 0));
    }

    #[test]
    fn a_dry_run_reads_only_the_table_of_contents() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            dry_run: true,
            online: true,
            contact: Some(CONTACT.to_string()),
            ..args(&dir)
        };
        let out = run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
        assert_eq!(out.exit_code, 0);
        assert!(out.text.contains("Plan for a disc with 3 audio tracks"));
        assert!(out.text.contains("ONE request to musicbrainz.org"));
        assert_eq!(spy.toc_reads.get(), 1);
        assert_eq!(
            spy.mb_requests.get() + spy.cover_requests.get() + spy.scans.get() + spy.rips.get(),
            0
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_contact_the_projects_page_is_used_and_a_bad_one_still_fails_before_the_drive() {
        let dir = scratch();
        let none = AutoArgs {
            online: true,
            contact: None,
            ..args(&dir)
        };
        assert_eq!(contact_for(&none).unwrap(), Contact::project());
        let spy = Spy::default();
        let bad = AutoArgs {
            online: true,
            contact: Some("just a name".to_string()),
            ..args(&dir)
        };
        match run_with(bad, ports(&spy, &dir, Fakes::default())) {
            Err(Failure::Usage(m)) => assert!(m.contains("--contact"), "{m}"),
            _ => panic!("expected a usage error"),
        }
        assert_eq!(spy.toc_reads.get(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_with_metadata_makes_no_request_and_writes_a_valid_summary() {
        let dir = scratch();
        let meta = dir.join("mine.json");
        fs::write(&meta, "{}").unwrap();
        let spy = Spy::default();
        let a = AutoArgs {
            metadata: Some(meta.clone()),
            ..args(&dir)
        };
        let out = run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        assert_eq!(spy.mb_requests.get() + spy.cover_requests.get(), 0);
        assert!(out.text.contains("run with --online"), "{}", out.text);
        assert!(out
            .text
            .contains("Securely extracted, not database verified"));

        let rip = spy.rip_args.borrow().clone().unwrap();
        assert_eq!(rip.metadata.as_deref(), Some(meta.as_path()));
        assert!(rip.cue && rip.flac.is_some());
        let unnamed = dir.join(format!("Unknown Album - {}", tag()));
        assert_eq!(
            rip.subchannel.as_deref(),
            Some(scan_path(&unnamed, &tag()).as_path())
        );
        assert_eq!(rip.offset, None, "no offset unless --offset is given");

        let summary = unnamed.join("disc-summary.json");
        let parsed = parse_summary(&fs::read_to_string(&summary).unwrap()).unwrap();
        assert!(!parsed.offset_validated);
        assert!(parsed.requests.is_empty());
        assert!(unnamed.join("disc-summary.md").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stored_cover_is_used_offline_and_without_names_and_nothing_is_sent() {
        for online in [false, true] {
            let dir = scratch();
            let unnamed = dir.join(format!("Unknown Album - {}", tag()));
            fs::create_dir_all(&unnamed).unwrap();
            let stored = cover_path(&unnamed, &tag(), true);
            fs::write(&stored, b"picture").unwrap();
            let spy = Spy::default();
            let a = AutoArgs {
                online,
                no_lookup: true,
                ..args(&dir)
            };
            let out = run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
            assert_eq!(out.exit_code, 0, "{}", out.text);
            assert_eq!(spy.cover_requests.get(), 0);
            let rip = spy.rip_args.borrow().clone().unwrap();
            assert_eq!(rip.cover, Some(stored), "{}", out.text);
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_picture_saved_while_the_answer_was_on_its_way_is_kept() {
        let dir = scratch();
        let first = AutoArgs {
            online: true,
            contact: Some(CONTACT.to_string()),
            no_cover: true,
            no_subchannel: true,
            pick: Some(musicbrainz_pick(1)),
            ..args(&dir)
        };
        let fakes = Fakes {
            mb_answer: Some(answer()),
            ..Fakes::default()
        };
        run_with(first, ports(&Spy::default(), &dir, fakes)).unwrap();
        let album = album_path(&dir, &tag());
        let folder = disc_dir(&dir, &tag(), Some(&album));
        fs::create_dir_all(&folder).unwrap();
        let mine = cover_path(&folder, &tag(), true);
        let got = fetch_cover_file(&album, &folder, &tag(), None, false, &mut |_, _| {
            fs::write(&mine, b"mine").unwrap();
            Ok(Outcome::Image {
                bytes: b"\xFF\xD8 downloaded".to_vec(),
                final_url: "https://archive.org/x".to_string(),
                hops: 1,
            })
        });
        assert!(got.sent);
        assert_eq!(got.path, Some(mine.clone()));
        assert!(!cover_path(&folder, &tag(), false).exists());
        assert!(matches!(got.outcome, StepOutcome::Skipped(ref m) if m.contains("already exists")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_cover_leaves_a_stored_picture_out() {
        let dir = scratch();
        let unnamed = dir.join(format!("Unknown Album - {}", tag()));
        fs::create_dir_all(&unnamed).unwrap();
        fs::write(cover_path(&unnamed, &tag(), false), b"picture").unwrap();
        let spy = Spy::default();
        let a = AutoArgs {
            no_cover: true,
            ..args(&dir)
        };
        run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
        assert_eq!(spy.rip_args.borrow().clone().unwrap().cover, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_candidates_stop_the_run_and_a_pick_reuses_the_saved_answer() {
        let dir = scratch();
        let base = AutoArgs {
            online: true,
            contact: Some(CONTACT.to_string()),
            no_cover: true,
            no_subchannel: true,
            ..args(&dir)
        };
        let spy = Spy::default();
        let fakes = Fakes {
            mb_answer: Some(answer()),
            ..Fakes::default()
        };
        let out = run_with(base.clone(), ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(out.exit_code, 2, "{}", out.text);
        assert!(out.text.contains("--pick"));
        assert_eq!(spy.mb_requests.get(), 1);
        assert_eq!(spy.rips.get(), 0, "nothing is ripped before the choice");
        assert!(!album_path(&dir, &tag()).exists());
        assert!(out.text.contains("No track was ripped"));

        // The second run picks one; the saved answer is read again, no second request.
        let spy2 = Spy::default();
        let a = AutoArgs {
            pick: Some(musicbrainz_pick(1)),
            ..base
        };
        let out = run_with(a, ports(&spy2, &dir, Fakes::default())).unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        assert_eq!(spy2.mb_requests.get(), 0);
        assert!(album_path(&dir, &tag()).exists());
        assert_eq!(spy2.rips.get(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cover_already_in_the_folder_is_used_and_nothing_is_asked() {
        let dir = scratch();
        let t = tag();
        fs::write(cover_path(&dir, &t, false), b"picture").unwrap();
        let asked = Cell::new(0);
        let got = fetch_cover_file(
            &dir.join("album.json"), // never read: the cover is already there
            &dir,
            &t,
            None,
            false,
            &mut |_, _| {
                asked.set(asked.get() + 1);
                Err("no network in this test".to_string())
            },
        );
        assert_eq!(asked.get(), 0);
        assert!(!got.sent);
        assert_eq!(got.path, Some(cover_path(&dir, &t, false)));
        assert!(
            matches!(got.outcome, StepOutcome::Skipped(ref m) if m.contains("already exists")),
            "the step says it was already there"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overwrite_looks_the_cover_up_again_even_when_one_is_there() {
        let dir = scratch();
        let t = tag();
        fs::write(cover_path(&dir, &t, false), b"picture").unwrap();
        let got = fetch_cover_file(
            &dir.join("missing-album.json"),
            &dir,
            &t,
            None,
            true,
            &mut |_, _| Err("no network in this test".to_string()),
        );
        // The metadata cannot be read, so it fails before any request; the point is that the
        // existing file did not short-circuit the lookup.
        assert!(matches!(got.outcome, StepOutcome::Failed(_)));
        assert!(got.path.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_summary_lists_the_requests_and_never_the_contact() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            online: true,
            contact: Some(CONTACT.to_string()),
            pick: Some(musicbrainz_pick(1)),
            no_subchannel: true,
            ..args(&dir)
        };
        let fakes = Fakes {
            mb_answer: Some(answer()),
            cover: Some(Outcome::NoCover),
            ..Fakes::default()
        };
        let out = run_with(a, ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        assert_eq!(spy.mb_requests.get(), 1);
        assert_eq!(spy.cover_requests.get(), 1);
        let dirp = disc_dir(&dir, &tag(), None);
        let json = fs::read_to_string(dirp.join("disc-summary.json")).unwrap();
        let md = fs::read_to_string(dirp.join("disc-summary.md")).unwrap();
        for text in [&json, &md] {
            assert!(text.contains("musicbrainz.org"));
            assert!(text.contains("coverartarchive.org"));
            assert!(!text.contains("example.org"), "the contact leaked");
            assert!(!text.contains("Test User"), "the contact leaked");
        }
        // Nothing the run wrote in --out holds the contact either.
        for folder in [&dir, &dirp] {
            for entry in fs::read_dir(folder).unwrap() {
                let p = entry.unwrap().path();
                if p.is_file() {
                    let body = fs::read_to_string(&p).unwrap_or_default();
                    assert!(!body.contains("Test User"), "{}", p.display());
                }
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_output_is_a_choice_for_the_owner_and_no_summary_is_written() {
        let dir = scratch();
        let meta = dir.join("m.json");
        fs::write(&meta, "{}").unwrap();
        let spy = Spy::default();
        let a = AutoArgs {
            metadata: Some(meta),
            no_subchannel: true,
            ..args(&dir)
        };
        let fakes = Fakes {
            rip_result: Some(Err(Failure::Usage(
                "x/01.flac already exists; use --overwrite to replace it".to_string(),
            ))),
            ..Fakes::default()
        };
        let out = run_with(a, ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(out.exit_code, 2, "{}", out.text);
        assert!(out.text.contains("No track was ripped"));
        assert!(!dir.join("Band").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scan_that_cannot_be_had_does_not_stop_the_rip() {
        let dir = scratch();
        let meta = dir.join("m.json");
        fs::write(&meta, "{}").unwrap();
        let spy = Spy::default();
        let a = AutoArgs {
            metadata: Some(meta),
            ..args(&dir)
        };
        let fakes = Fakes {
            scan_fails: true,
            ..Fakes::default()
        };
        let out = run_with(a, ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        assert!(out.text.contains("no scan"), "{}", out.text);
        assert_eq!(spy.rips.get(), 1);
        assert!(spy.rip_args.borrow().as_ref().unwrap().subchannel.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_exit_code_follows_the_rip_when_the_steps_all_finished() {
        let dir = scratch();
        let meta = dir.join("m.json");
        fs::write(&meta, "{}").unwrap();
        let spy = Spy::default();
        let mut bad = good_rip(&dir, None);
        bad.tracks[1].status = "uncertain".to_string();
        bad.exit_code = 1;
        let a = AutoArgs {
            metadata: Some(meta),
            no_subchannel: true,
            ..args(&dir)
        };
        let fakes = Fakes {
            rip_result: Some(Ok(bad)),
            ..Fakes::default()
        };
        let out = run_with(a, ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(out.exit_code, 1);
        assert!(out.text.contains("Needs attention"), "{}", out.text);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_offset_is_the_validated_one_only_for_a_drive_with_a_record() {
        let dud = (
            "hp HLDS".to_string(),
            "DVDROM DUD1N".to_string(),
            "MDM2".to_string(),
        );
        let other = ("ACME".to_string(), "CD 9000".to_string(), "1.0".to_string());
        // The validated +6 cannot cover a disc's last track, so it is never applied by itself.
        let (o, validated, how) = resolve_offset(None, Some(&dud));
        assert_eq!((o, validated), (None, false));
        assert!(
            how.contains("native alignment") && how.contains("+6"),
            "{how}"
        );
        assert_eq!(resolve_offset(None, Some(&other)).0, None);
        assert!(!resolve_offset(None, Some(&other)).1);
        assert!(resolve_offset(Some(6), Some(&dud)).1);
        let (o, validated, _) = resolve_offset(Some(7), Some(&dud));
        assert_eq!(o, Some(7));
        assert!(!validated, "an offset nobody validated stays unvalidated");
        assert!(!resolve_offset(None, None).1);
    }

    #[test]
    fn the_caller_can_leave_the_lookup_out_even_online() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            online: true,
            contact: Some(CONTACT.to_string()),
            no_lookup: true,
            no_cover: true,
            no_subchannel: true,
            ..args(&dir)
        };
        let fakes = Fakes {
            mb_answer: Some(answer()),
            ..Fakes::default()
        };
        let out = run_with(a, ports(&spy, &dir, fakes)).unwrap();
        assert_eq!(spy.mb_requests.get(), 0, "{}", out.text);
        assert!(out.text.contains("handled by the caller"), "{}", out.text);
        assert!(!album_path(&dir, &tag()).exists());
        assert_eq!(spy.rips.get(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    fn album_file(dir: &Path, extra: &str) -> PathBuf {
        let meta = dir.join("m.json");
        fs::write(
            &meta,
            format!(
                r#"{{"title":"Violin: Concerto","artist":"Beethoven","date":"1985",{extra}
                "tracks":[{{"number":1,"title":"One"}}]}}"#
            ),
        )
        .unwrap();
        meta
    }

    #[test]
    fn the_plan_names_the_disc_folder_where_it_is_known_and_says_when_it_is_not_yet() {
        let dir = scratch();
        let t = toc();
        let plain = plan_text(&args(&dir), &t);
        let unknown = dir.join(format!("Unknown Album - {}", tag()));
        assert!(plain.contains(&unknown.display().to_string()), "{plain}");
        let named = plan_text(
            &AutoArgs {
                metadata: Some(album_file(&dir, "")),
                ..args(&dir)
            },
            &t,
        );
        let folder = dir.join("Beethoven").join("1985 - Violin_ Concerto");
        assert!(named.contains(&folder.display().to_string()), "{named}");
        let online = plan_text(
            &AutoArgs {
                online: true,
                contact: None,
                ..args(&dir)
            },
            &t,
        );
        assert!(online.contains("<artist>"), "{online}");
        assert!(online.contains("once the names are chosen"), "{online}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_named_disc_is_ripped_into_its_artist_year_and_album_folder_with_its_scan() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            metadata: Some(album_file(&dir, "")),
            ..args(&dir)
        };
        let out = run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
        let folder = dir.join("Beethoven").join("1985 - Violin_ Concerto");
        let rip_args = spy.rip_args.borrow().clone().unwrap();
        assert_eq!(rip_args.disc_dir, Some(folder.clone()));
        assert!(
            folder
                .join(format!("subchannel-scan-{}.json", tag()))
                .is_file(),
            "{}",
            out.text
        );
        assert!(
            !dir.join(format!("subchannel-scan-{}.json", tag())).exists(),
            "the scan belongs in the disc folder, not the output folder"
        );
        assert!(folder.join("disc-summary.json").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disc_of_a_multi_disc_album_gets_a_disc_sub_folder_for_everything() {
        let dir = scratch();
        let spy = Spy::default();
        let a = AutoArgs {
            metadata: Some(album_file(&dir, r#""disc":2,"disc_total":3,"#)),
            ..args(&dir)
        };
        run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
        let folder = dir
            .join("Beethoven")
            .join("1985 - Violin_ Concerto")
            .join("Disc 2");
        assert_eq!(
            spy.rip_args.borrow().clone().unwrap().disc_dir,
            Some(folder.clone())
        );
        assert!(folder
            .join(format!("subchannel-scan-{}.json", tag()))
            .is_file());
        assert!(folder.join("disc-summary.json").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_disc_without_names_is_ripped_into_an_unknown_album_folder_named_by_its_id() {
        let dir = scratch();
        let spy = Spy::default();
        run_with(args(&dir), ports(&spy, &dir, Fakes::default())).unwrap();
        let folder = dir.join(format!("Unknown Album - {}", tag()));
        assert_eq!(
            spy.rip_args.borrow().clone().unwrap().disc_dir,
            Some(folder.clone())
        );
        assert!(folder
            .join(format!("subchannel-scan-{}.json", tag()))
            .is_file());
        assert!(folder.join("disc-summary.json").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_progressive_jpeg_cover_is_saved_and_its_step_says_some_players_may_not_show_it() {
        let dir = scratch();
        let meta = dir.join("m.json");
        fs::write(
            &meta,
            r#"{"title":"Album","artist":"Band",
            "musicbrainz_release_id":"ad96923b-54ba-353a-9c22-7703743dbfaf",
            "tracks":[{"number":1,"title":"One"}]}"#,
        )
        .unwrap();
        let mut jpeg = vec![
            0xFF, 0xD8, 0xFF, 0xC2, 0x00, 0x11, 8, 0x01, 0xF4, 0x01, 0xF4,
        ];
        jpeg.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 0xFF, 0xD9]);
        let spy = Spy::default();
        let fakes = Fakes {
            cover: Some(Outcome::Image {
                bytes: jpeg.clone(),
                final_url: "https://archive.org/x.jpg".to_string(),
                hops: 1,
            }),
            ..Fakes::default()
        };
        let a = AutoArgs {
            online: true,
            contact: None,
            metadata: Some(meta),
            no_subchannel: true,
            ..args(&dir)
        };
        let out = run_with(a, ports(&spy, &dir, fakes)).unwrap();
        let cover_step = out
            .summary
            .expect("tracks were ripped")
            .steps
            .into_iter()
            .find(|s| s.name == "cover")
            .expect("a cover step");
        assert_eq!(cover_step.outcome, "done", "{}", out.text);
        assert!(
            cover_step.detail.contains("progressive JPEG"),
            "{}",
            cover_step.detail
        );
        assert!(
            cover_step.detail.contains("someone's artwork"),
            "{}",
            cover_step.detail
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn steps_are_reported_as_they_happen_and_the_summary_is_handed_back() {
        let dir = scratch();
        let meta = dir.join("m.json");
        fs::write(&meta, "{}").unwrap();
        let spy = Spy::default();
        let (sink, seen) = crate::events::collecting_sink();
        let mut p = ports(&spy, &dir, Fakes::default());
        p.events = sink;
        let a = AutoArgs {
            metadata: Some(meta),
            no_subchannel: true,
            ..args(&dir)
        };
        let out = run_with(a, p).unwrap();
        let steps: Vec<(String, String)> = seen
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                Event::Step { name, state, .. } => Some((name.clone(), state.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            steps.first(),
            Some(&("disc".to_string(), "started".to_string()))
        );
        assert!(
            steps.contains(&("rip".to_string(), "done".to_string())),
            "{steps:?}"
        );
        let summary = out.summary.expect("tracks were ripped");
        assert_eq!(summary.state, "securely_extracted_not_database_verified");
        assert!(out.summary_path.unwrap().ends_with("disc-summary.json"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_discs_names_cover_and_scan_in_the_same_folder_are_not_used() {
        let dir = scratch();
        // Files left by a different disc in the same output folder.
        fs::write(album_path(&dir, "some-other-disc"), "{}").unwrap();
        fs::write(cover_path(&dir, "some-other-disc", false), b"x").unwrap();
        fs::write(scan_path(&dir, "some-other-disc"), "{}").unwrap();
        let spy = Spy::default();
        let a = AutoArgs { ..args(&dir) };
        let out = run_with(a, ports(&spy, &dir, Fakes::default())).unwrap();
        assert_eq!(out.exit_code, 0, "{}", out.text);
        let rip = spy.rip_args.borrow().clone().unwrap();
        assert_eq!(rip.metadata, None, "the other disc's names were used");
        assert_eq!(rip.cover, None, "the other disc's cover was used");
        // The scan step ran for this disc (the fake writes its own file) instead of reusing the other's.
        assert_eq!(spy.scans.get(), 1);
        let own = dir.join(format!("Unknown Album - {}", tag()));
        assert!(scan_path(&own, &tag()).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
