//! The messages between the desktop window and the engine, and the code that answers them.
//!
//! The page sends one JSON request per message and gets exactly one JSON reply. This module
//! checks every request strictly (unknown fields, wrong version, bad values are refused) and
//! hands the work to a `Backend`, so the tests need no drive and no window. The page is only
//! presentation: it can ask what the drive and disc are, never do anything the command line
//! cannot.
//!
//! Protocol version 1: `list_drives` and `read_disc{drive}`. See `docs/ipc-protocol.md`.

use drive_discovery::Toc;
use serde_json::{json, Map, Value};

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

/// Where answers come from: the real drives, or a fake in a test.
pub trait Backend {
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
        _ => reply_err(Some(id), "unknown request type"),
    }
}

// ---- the real drives ----

/// The real backend: Windows' optical drives through the same code the command line uses.
pub struct DriveBackend;

fn identity_of(transport: &mmc_transport::SptiTransport) -> Option<(String, String, String)> {
    drive_discovery::read_inquiry(transport, &mmc_transport::CancelToken::new())
        .ok()
        .map(|i| (i.vendor, i.product, i.revision))
}

impl Backend for DriveBackend {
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

    struct Fake;

    impl Backend for Fake {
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
        serde_json::from_str(&handle(&Fake, text)).expect("a reply is always JSON")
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
}
