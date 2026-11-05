//! The messages between the desktop window and the engine, and the code that answers them.
//!
//! The page sends one JSON request per message and gets exactly one JSON reply. This module
//! checks every request strictly (unknown fields, wrong version, bad values are refused) and
//! hands the work to a `Backend`, so the tests need no drive and no window. The page is only
//! presentation: it can ask what the drive and disc are, never do anything the command line
//! cannot.
//!
//! Protocol version 1: `list_drives`, `read_disc`, `get_settings`, `set_settings`, `plan_lookup`,
//! `lookup` and `choose_names`. See `docs/ipc-protocol.md`.

use drive_discovery::Toc;
use musicbrainz::Candidate;
use serde_json::{json, Map, Value};

use crate::names;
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
    pub index: usize,
    pub approximate: bool,
    pub release_id: String,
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

/// The release the person chose, as written to the album file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenView {
    pub album_path: String,
    pub title: String,
    pub artist: String,
    pub date: Option<String>,
    pub tracks: Vec<(u8, String)>,
}

/// Where answers come from: the real drives, or a fake in a test.
pub trait Backend {
    fn settings(&self) -> Result<Settings, String>;
    fn set_settings(&self, update: Update) -> Result<Settings, String>;
    /// Ask MusicBrainz about the disc in the drive (one request, or none if the answer is
    /// already saved). The dispatcher calls this only after the page confirmed the request.
    fn lookup_names(&self, letter: char) -> Result<Vec<CandidateView>, String>;
    /// Keep candidate `index` (from 1) as the disc's names.
    fn choose_names(&self, letter: char, index: usize) -> Result<ChosenView, String>;
    fn list_drives(&self) -> Vec<DriveView>;
    /// The disc in the drive, or why there is none to describe (no disc, not ready, ...).
    fn read_disc(&self, letter: char) -> Result<DiscView, String>;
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

/// Answer one request. Always returns a reply, never panics on bad input.
pub fn handle(backend: &dyn Backend, text: &str) -> String {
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
            let contact_set = match backend.settings() {
                Ok(s) => s.contact.is_some(),
                Err(e) => return reply_err(Some(id), &e),
            };
            reply_ok(
                id,
                json!({
                    "requests": [{
                        "host": "musicbrainz.org",
                        "purpose": "one lookup by disc ID: sends the disc's table of contents, \
                                    and your contact in the request header",
                    }],
                    "contact_set": contact_set,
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
                Ok(list) => reply_ok(
                    id,
                    json!({ "candidates": list.iter().map(candidate_json).collect::<Vec<_>>() }),
                ),
                Err(e) => reply_err(Some(id), &e),
            }
        }
        "choose_names" => {
            if let Err(e) = only_keys(&object, &["v", "id", "type", "drive", "index"]) {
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
            match backend.choose_names(letter, index) {
                Ok(c) => reply_ok(id, chosen_json(&c)),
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
}

impl DriveBackend {
    pub fn new(store: SettingsStore) -> Self {
        Self { store }
    }

    /// The per-user settings file (`%APPDATA%\FlacRipper\settings.json`).
    pub fn standard() -> Self {
        Self::new(SettingsStore::standard())
    }

    fn disc_of(&self, letter: char) -> Result<crate::musicbrainz_cmd::Disc, String> {
        let transport = mmc_transport::SptiTransport::open(letter)
            .map_err(|e| format!("cannot open drive {letter}: {e}"))?;
        let info = drive_discovery::probe_toc(&transport, &mmc_transport::CancelToken::new());
        let toc = info
            .toc
            .value
            .ok_or_else(|| format!("no table of contents: {}", info.toc.source))?;
        crate::musicbrainz_cmd::disc_from_toc(toc).map_err(|e| e.to_string())
    }
}

fn identity_of(transport: &mmc_transport::SptiTransport) -> Option<(String, String, String)> {
    drive_discovery::read_inquiry(transport, &mmc_transport::CancelToken::new())
        .ok()
        .map(|i| (i.vendor, i.product, i.revision))
}

impl Backend for DriveBackend {
    fn settings(&self) -> Result<Settings, String> {
        self.store.load()
    }

    fn set_settings(&self, update: Update) -> Result<Settings, String> {
        self.store.update(&update)
    }

    fn lookup_names(&self, letter: char) -> Result<Vec<CandidateView>, String> {
        let settings = self.store.load()?;
        let given = settings.contact.ok_or_else(|| {
            "set your contact in Settings first: MusicBrainz asks every program to give one. \
             Nothing was sent."
                .to_string()
        })?;
        let contact = musicbrainz_fetch::Contact::new(&given)
            .map_err(|e| format!("the saved contact is not usable: {e}. Nothing was sent."))?;
        let disc = self.disc_of(letter)?;
        let found = names::lookup(
            &disc,
            std::path::Path::new(&settings.out_dir),
            &contact,
            &mut |url, c| {
                musicbrainz_fetch::fetch_lookup(url, c, &musicbrainz_fetch::FetchLimits::default())
                    .map_err(|e| e.to_string())
            },
        )?;
        Ok(found.candidates.iter().map(CandidateView::from).collect())
    }

    fn choose_names(&self, letter: char, index: usize) -> Result<ChosenView, String> {
        let settings = self.store.load()?;
        let disc = self.disc_of(letter)?;
        let (path, c) = names::choose(&disc, std::path::Path::new(&settings.out_dir), index)?;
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
        let (_, _, note) = crate::auto_cmd::resolve_offset(None, identity.as_ref());
        Ok(DiscView::from_toc(&toc, note))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::{Cell, RefCell};

    struct Fake {
        lookups: Cell<u32>,
        chosen: Cell<Option<usize>>,
        settings: RefCell<Settings>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake {
                lookups: Cell::new(0),
                chosen: Cell::new(None),
                settings: RefCell::new(Settings {
                    out_dir: "C:\\Music".into(),
                    contact: None,
                }),
            }
        }
    }

    impl Backend for Fake {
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
        fn lookup_names(&self, _letter: char) -> Result<Vec<CandidateView>, String> {
            self.lookups.set(self.lookups.get() + 1);
            if self.settings.borrow().contact.is_none() {
                return Err("set your contact in Settings first".into());
            }
            Ok(vec![CandidateView {
                index: 1,
                approximate: false,
                release_id: "r1".into(),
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
            }])
        }
        fn choose_names(&self, _letter: char, index: usize) -> Result<ChosenView, String> {
            self.chosen.set(Some(index));
            Ok(ChosenView {
                album_path: "C:\\Music\\album.json".into(),
                title: "Album".into(),
                artist: "Band".into(),
                date: None,
                tracks: vec![(1, "One".into())],
            })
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
    fn the_plan_lists_the_one_request_and_sends_nothing() {
        let fake = Fake::new();
        let r = reply_with(&fake, r#"{"v":1,"id":1,"type":"plan_lookup","drive":"G"}"#);
        assert_eq!(r["ok"], true);
        let requests = r["result"]["requests"].as_array().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["host"], "musicbrainz.org");
        assert_eq!(r["result"]["contact_set"], false);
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
    fn a_lookup_without_a_contact_says_so() {
        let r = reply(r#"{"v":1,"id":1,"type":"lookup","drive":"G","confirmed":true}"#);
        assert_eq!(r["ok"], false);
        assert!(r["error"].as_str().unwrap().contains("contact"));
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
}
