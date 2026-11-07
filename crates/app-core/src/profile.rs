//! The drive profile: what the program knows about each optical drive it can rip with, built the
//! first time the program runs and kept in `drives.json` beside the program (see `portable`).
//!
//! The profile is a record, not a test result. What a drive reports about itself (its identity, the
//! features and CD capabilities it advertises) is stored as advertised: the drive said so, nothing
//! was demonstrated. The only checks made without a disc are that the drive can be opened, answers
//! INQUIRY and is an optical drive that does not say it lacks CD-DA commands. A check with a disc in
//! the drive (that its table of contents can be read) is added the first time there is one. The
//! heavy tests (cache, lead-out, speed) are `discovery report`'s job and are not run here.
//!
//! The person may set a read offset per drive. It is applied when ripping and always stays
//! "not validated" unless a recorded measurement says otherwise (`resolve_offset` decides that).
//!
//! The file is read strictly (unknown keys and wrong types are errors, never silently dropped) and
//! written whole through a temporary file, so a crash cannot leave half of it.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

pub const PROFILE_SCHEMA: &str = "1.0";

/// The largest offset the person may set, in samples (ten sectors). Real drives sit within a few
/// hundred; anything larger is a typing mistake.
pub const MAX_OFFSET_SAMPLES: i32 = 5880;

/// What the drive says about itself. `None` means the drive did not say (or was not asked).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Advertised {
    pub cd_da_commands: Option<bool>,
    pub c2_pointers: Option<bool>,
    pub stream_accurate: Option<bool>,
    pub cd_text: Option<bool>,
    pub profiles: Vec<String>,
}

/// The check made with a disc in the drive. `status` is `pending` (no disc has been there yet),
/// `toc_read` (the table of contents was read) or `failed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscCheck {
    pub status: String,
    pub detail: String,
    pub checked_utc: Option<String>,
}

impl DiscCheck {
    pub fn pending() -> Self {
        Self {
            status: "pending".to_string(),
            detail: "no disc has been in this drive since the profile was made".to_string(),
            checked_utc: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveProfile {
    /// `estimate::drive_key`: vendor, product and firmware, so a profile follows the drive
    /// model and firmware, not its drive letter.
    pub key: String,
    pub vendor: String,
    pub product: String,
    pub revision: String,
    /// The drive letter it had when last seen. Letters change; the key does not.
    pub last_letter: String,
    pub profiled_utc: String,
    pub usable: bool,
    /// Why the drive is not usable; empty when it is.
    pub reasons: Vec<String>,
    pub advertised: Advertised,
    pub disc_check: DiscCheck,
    /// The read offset the person set for this drive, in samples; `None` is the drive's native
    /// alignment. Never marked validated here.
    pub offset: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profiles {
    pub schema_version: String,
    pub drives: Vec<DriveProfile>,
}

impl Profiles {
    pub fn find(&self, key: &str) -> Option<&DriveProfile> {
        self.drives.iter().find(|d| d.key == key)
    }
}

// ---- the file's text: written and read by hand, strictly ----

fn only_keys(object: &Map<String, Value>, allowed: &[&str], what: &str) -> Result<(), String> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!(
                "the drive profile has an unknown key {key:?} in {what}"
            ));
        }
    }
    Ok(())
}

fn object<'a>(v: &'a Value, what: &str) -> Result<&'a Map<String, Value>, String> {
    v.as_object()
        .ok_or_else(|| format!("the drive profile: {what} must be an object"))
}

fn text(o: &Map<String, Value>, key: &str) -> Result<String, String> {
    o.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("the drive profile: {key:?} must be text"))
}

fn flag(o: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!(
            "the drive profile: {key:?} must be true, false or null"
        )),
    }
}

fn text_list(o: &Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    o.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("the drive profile: {key:?} must be a list"))?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("the drive profile: every entry of {key:?} must be text"))
        })
        .collect()
}

impl Advertised {
    fn to_json(&self) -> Value {
        json!({
            "cd_da_commands": self.cd_da_commands,
            "c2_pointers": self.c2_pointers,
            "stream_accurate": self.stream_accurate,
            "cd_text": self.cd_text,
            "profiles": self.profiles,
        })
    }

    fn from_json(v: &Value) -> Result<Self, String> {
        let o = object(v, "advertised")?;
        only_keys(
            o,
            &[
                "cd_da_commands",
                "c2_pointers",
                "stream_accurate",
                "cd_text",
                "profiles",
            ],
            "advertised",
        )?;
        Ok(Self {
            cd_da_commands: flag(o, "cd_da_commands")?,
            c2_pointers: flag(o, "c2_pointers")?,
            stream_accurate: flag(o, "stream_accurate")?,
            cd_text: flag(o, "cd_text")?,
            profiles: text_list(o, "profiles")?,
        })
    }
}

impl DiscCheck {
    fn to_json(&self) -> Value {
        json!({"status": self.status, "detail": self.detail, "checked_utc": self.checked_utc})
    }

    fn from_json(v: &Value) -> Result<Self, String> {
        let o = object(v, "disc_check")?;
        only_keys(o, &["status", "detail", "checked_utc"], "disc_check")?;
        let checked_utc = match o.get("checked_utc") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                return Err("the drive profile: \"checked_utc\" must be text or null".to_string())
            }
        };
        Ok(Self {
            status: text(o, "status")?,
            detail: text(o, "detail")?,
            checked_utc,
        })
    }
}

impl DriveProfile {
    fn to_json(&self) -> Value {
        json!({
            "key": self.key,
            "vendor": self.vendor,
            "product": self.product,
            "revision": self.revision,
            "last_letter": self.last_letter,
            "profiled_utc": self.profiled_utc,
            "usable": self.usable,
            "reasons": self.reasons,
            "advertised": self.advertised.to_json(),
            "disc_check": self.disc_check.to_json(),
            "offset": self.offset,
        })
    }

    fn from_json(v: &Value) -> Result<Self, String> {
        let o = object(v, "a drive")?;
        only_keys(
            o,
            &[
                "key",
                "vendor",
                "product",
                "revision",
                "last_letter",
                "profiled_utc",
                "usable",
                "reasons",
                "advertised",
                "disc_check",
                "offset",
            ],
            "a drive",
        )?;
        let offset = match o.get("offset") {
            None | Some(Value::Null) => None,
            Some(n) => Some(
                n.as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or("the drive profile: \"offset\" must be a whole number or null")?,
            ),
        };
        let usable = flag(o, "usable")?
            .ok_or_else(|| "the drive profile: \"usable\" must be true or false".to_string())?;
        let advertised = o
            .get("advertised")
            .ok_or("the drive profile: \"advertised\" is missing")?;
        let disc_check = o
            .get("disc_check")
            .ok_or("the drive profile: \"disc_check\" is missing")?;
        Ok(Self {
            key: text(o, "key")?,
            vendor: text(o, "vendor")?,
            product: text(o, "product")?,
            revision: text(o, "revision")?,
            last_letter: text(o, "last_letter")?,
            profiled_utc: text(o, "profiled_utc")?,
            usable,
            reasons: text_list(o, "reasons")?,
            advertised: Advertised::from_json(advertised)?,
            disc_check: DiscCheck::from_json(disc_check)?,
            offset,
        })
    }
}

impl Profiles {
    /// The file's content as JSON (the keys of the structs above, nothing else).
    pub fn to_json(&self) -> Value {
        json!({
            "schema_version": self.schema_version,
            "drives": self.drives.iter().map(DriveProfile::to_json).collect::<Vec<_>>(),
        })
    }
}

/// What was learned about one drive, before it becomes a profile.
#[derive(Debug, Clone)]
pub struct Facts {
    pub letter: char,
    /// Vendor, product and revision from INQUIRY; `None` when the drive did not answer.
    pub identity: Option<(String, String, String)>,
    /// INQUIRY says the device is a CD/DVD drive.
    pub optical: bool,
    /// Why the drive could not be opened, when it could not.
    pub open_error: Option<String>,
    pub advertised: Advertised,
    pub now_utc: String,
}

/// Build one drive's profile. The verdict follows fixed rules and lists every reason it is "no".
pub fn build(facts: Facts) -> DriveProfile {
    let mut reasons = Vec::new();
    if let Some(e) = &facts.open_error {
        reasons.push(format!("the drive could not be opened: {e}"));
    } else if facts.identity.is_none() {
        reasons.push("the drive did not answer the INQUIRY command".to_string());
    } else if !facts.optical {
        reasons.push("the device is not an optical drive".to_string());
    }
    if facts.advertised.cd_da_commands == Some(false) {
        reasons.push(
            "the drive says it does not support the CD-DA read commands, so it cannot read audio \
             CDs"
            .to_string(),
        );
    }
    let (vendor, product, revision) = facts.identity.clone().unwrap_or_default();
    DriveProfile {
        key: crate::estimate::drive_key(&vendor, &product, &revision),
        vendor,
        product,
        revision,
        last_letter: facts.letter.to_string(),
        profiled_utc: facts.now_utc,
        usable: reasons.is_empty(),
        reasons,
        advertised: facts.advertised,
        disc_check: DiscCheck::pending(),
        offset: None,
    }
}

/// A rebuilt set of profiles that keeps what the person and earlier runs decided: each drive's
/// offset, and its disc check unless the drive is still waiting for one. A drive that is not
/// connected now keeps its old profile (it may come back).
pub fn merge(old: Option<&Profiles>, fresh: Vec<DriveProfile>) -> Profiles {
    let mut drives: Vec<DriveProfile> = Vec::new();
    for mut d in fresh {
        if let Some(before) = old.and_then(|o| o.find(&d.key)) {
            d.offset = before.offset;
            if before.disc_check.status != "pending" {
                d.disc_check = before.disc_check.clone();
            }
        }
        // Two drives of the same model and firmware share a key; the first is kept.
        if !drives.iter().any(|x| x.key == d.key) {
            drives.push(d);
        }
    }
    if let Some(o) = old {
        for before in &o.drives {
            if !drives.iter().any(|x| x.key == before.key) {
                drives.push(before.clone());
            }
        }
    }
    Profiles {
        schema_version: PROFILE_SCHEMA.to_string(),
        drives,
    }
}

fn check_offset(samples: i32) -> Result<(), String> {
    if samples.abs() > MAX_OFFSET_SAMPLES {
        return Err(format!(
            "an offset of {samples} samples is out of range (at most {MAX_OFFSET_SAMPLES} either way)"
        ));
    }
    Ok(())
}

/// Parse and check a profile file's text.
pub fn parse(text_in: &str) -> Result<Profiles, String> {
    let value: Value = serde_json::from_str(text_in)
        .map_err(|e| format!("the drive profile is not valid: {e}"))?;
    let root = object(&value, "the file")?;
    only_keys(root, &["schema_version", "drives"], "the file")?;
    let schema_version = text(root, "schema_version")?;
    let drives = root
        .get("drives")
        .and_then(Value::as_array)
        .ok_or("the drive profile: \"drives\" must be a list")?
        .iter()
        .map(DriveProfile::from_json)
        .collect::<Result<Vec<_>, _>>()?;
    let profiles = Profiles {
        schema_version,
        drives,
    };
    if profiles.schema_version != PROFILE_SCHEMA {
        return Err(format!(
            "the drive profile has schema version {}, this program reads {PROFILE_SCHEMA}",
            profiles.schema_version
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for d in &profiles.drives {
        if !seen.insert(d.key.clone()) {
            return Err(format!("the drive profile lists {:?} twice", d.key));
        }
        if let Some(o) = d.offset {
            check_offset(o).map_err(|e| format!("the drive profile for {:?}: {e}", d.key))?;
        }
        if !["pending", "toc_read", "failed"].contains(&d.disc_check.status.as_str()) {
            return Err(format!(
                "the drive profile for {:?} has an unknown disc check status {:?}",
                d.key, d.disc_check.status
            ));
        }
    }
    Ok(profiles)
}

pub struct ProfileStore {
    path: PathBuf,
}

impl ProfileStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// `drives.json` beside the program, or `FLACRIPPER_DRIVES` when set (tests, hardware checks).
    pub fn standard() -> Self {
        if let Some(p) = std::env::var_os("FLACRIPPER_DRIVES") {
            return Self::new(PathBuf::from(p));
        }
        Self::new(crate::portable::drives_path_in(&crate::portable::app_dir()))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The saved profiles; `None` when nothing has been saved yet (the first run). A file that
    /// cannot be read or understood is an error to show, never silently replaced.
    pub fn load(&self) -> Result<Option<Profiles>, String> {
        match fs::read_to_string(&self.path) {
            Ok(text) => parse(&text).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("cannot read {}: {e}", self.path.display())),
        }
    }

    pub fn save(&self, profiles: &Profiles) -> Result<(), String> {
        let mut text =
            serde_json::to_string_pretty(&profiles.to_json()).expect("profiles always serialize");
        text.push('\n');
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, text)
            .and_then(|()| fs::rename(&temporary, &self.path))
            .map_err(|e| format!("cannot save {}: {e}", self.path.display()))
    }

    /// Set or clear (`None`) a drive's read offset and save. Nothing is written when the offset
    /// is out of range or the drive is not in the profile.
    pub fn set_offset(&self, key: &str, samples: Option<i32>) -> Result<Profiles, String> {
        let mut profiles = self
            .load()?
            .ok_or("there is no drive profile yet; start the program with a drive connected")?;
        if let Some(o) = samples {
            check_offset(o)?;
        }
        let drive = profiles
            .drives
            .iter_mut()
            .find(|d| d.key == key)
            .ok_or_else(|| format!("no drive {key:?} in the profile"))?;
        drive.offset = samples;
        self.save(&profiles)?;
        Ok(profiles)
    }

    /// Record the result of a check made with a disc in the drive.
    pub fn record_disc_check(&self, key: &str, check: DiscCheck) -> Result<(), String> {
        let Some(mut profiles) = self.load()? else {
            return Ok(());
        };
        if let Some(d) = profiles.drives.iter_mut().find(|d| d.key == key) {
            d.disc_check = check;
            self.save(&profiles)?;
        }
        Ok(())
    }
}

/// What the real drive says about itself, gathered read-only: INQUIRY, GET CONFIGURATION and the
/// CD capabilities page. No disc is needed and nothing is written to the drive.
pub fn probe_drive(letter: char, now_utc: &str) -> DriveProfile {
    let mut facts = Facts {
        letter,
        identity: None,
        optical: false,
        open_error: None,
        advertised: Advertised::default(),
        now_utc: now_utc.to_string(),
    };
    match mmc_transport::SptiTransport::open(letter) {
        Err(e) => facts.open_error = Some(e.to_string()),
        Ok(transport) => {
            let cancel = mmc_transport::CancelToken::new();
            if let Ok(inquiry) = drive_discovery::read_inquiry(&transport, &cancel) {
                facts.optical = inquiry.is_optical();
                facts.identity = Some((inquiry.vendor, inquiry.product, inquiry.revision));
                let caps = drive_discovery::probe_capabilities(&transport, &cancel);
                facts.advertised = advertised_from(&caps);
            }
        }
    }
    build(facts)
}

fn advertised_from(caps: &drive_discovery::Capabilities) -> Advertised {
    let cd = caps.cd_capabilities.value.as_ref();
    let configuration = caps.configuration.value.as_ref();
    Advertised {
        cd_da_commands: cd.map(|c| c.cdda_commands_supported),
        c2_pointers: cd.map(|c| c.c2_pointers_supported),
        stream_accurate: cd.map(|c| c.cdda_stream_accurate),
        cd_text: configuration.and_then(|c| c.cd_read()).map(|r| r.cd_text),
        profiles: configuration
            .map(|c| c.profiles.iter().map(|p| p.name().to_string()).collect())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    fn facts(letter: char, product: &str) -> Facts {
        Facts {
            letter,
            identity: Some(("hp HLDS".into(), product.into(), "MDM2".into())),
            optical: true,
            open_error: None,
            advertised: Advertised {
                cd_da_commands: Some(true),
                c2_pointers: Some(true),
                stream_accurate: Some(false),
                cd_text: Some(true),
                profiles: vec!["CD-ROM".into(), "DVD-ROM".into()],
            },
            now_utc: "2026-11-06T20:00:00Z".into(),
        }
    }

    fn store() -> (ProfileStore, PathBuf) {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("flacripper-profile-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (ProfileStore::new(dir.join("drives.json")), dir)
    }

    #[test]
    fn a_drive_that_answers_and_reads_audio_is_usable_and_remembers_what_it_advertised() {
        let p = build(facts('G', "DVDROM DUD1N"));
        assert!(p.usable, "{:?}", p.reasons);
        assert!(p.reasons.is_empty());
        assert_eq!(
            p.key,
            crate::estimate::drive_key("hp HLDS", "DVDROM DUD1N", "MDM2")
        );
        assert_eq!(p.last_letter, "G");
        assert_eq!(p.advertised.cd_text, Some(true));
        assert_eq!(p.advertised.stream_accurate, Some(false));
        assert_eq!(p.disc_check.status, "pending");
        assert_eq!(p.offset, None, "no offset until the person sets one");
    }

    #[test]
    fn each_reason_a_drive_is_not_usable_is_listed() {
        let mut f = facts('H', "X");
        f.open_error = Some("access denied".into());
        let p = build(f);
        assert!(!p.usable);
        assert!(
            p.reasons[0].contains("could not be opened") && p.reasons[0].contains("access denied")
        );

        let mut f = facts('H', "X");
        f.identity = None;
        assert!(build(f).reasons[0].contains("INQUIRY"));

        let mut f = facts('H', "X");
        f.optical = false;
        assert!(build(f).reasons[0].contains("not an optical drive"));

        let mut f = facts('H', "X");
        f.advertised.cd_da_commands = Some(false);
        let p = build(f);
        assert!(!p.usable);
        assert!(p.reasons.iter().any(|r| r.contains("CD-DA")));
    }

    #[test]
    fn a_drive_that_does_not_say_whether_it_reads_cd_da_is_not_ruled_out() {
        let mut f = facts('H', "X");
        f.advertised.cd_da_commands = None;
        assert!(build(f).usable);
    }

    #[test]
    fn rebuilding_keeps_the_offset_and_a_finished_disc_check_and_drives_not_connected_now() {
        let mut first = build(facts('G', "DVDROM DUD1N"));
        first.offset = Some(6);
        first.disc_check = DiscCheck {
            status: "toc_read".into(),
            detail: "3 audio tracks".into(),
            checked_utc: Some("2026-11-06T21:00:00Z".into()),
        };
        let mut away = build(facts('H', "OTHER"));
        away.offset = Some(-12);
        let old = Profiles {
            schema_version: PROFILE_SCHEMA.into(),
            drives: vec![first.clone(), away.clone()],
        };
        let merged = merge(Some(&old), vec![build(facts('F', "DVDROM DUD1N"))]);
        assert_eq!(merged.drives.len(), 2);
        let again = merged.find(&first.key).unwrap();
        assert_eq!(again.last_letter, "F", "the letter is the current one");
        assert_eq!(again.offset, Some(6));
        assert_eq!(again.disc_check.status, "toc_read");
        assert_eq!(merged.find(&away.key).unwrap().offset, Some(-12));
    }

    #[test]
    fn two_drives_of_the_same_model_and_firmware_share_one_profile() {
        let merged = merge(None, vec![build(facts('G', "A")), build(facts('H', "A"))]);
        assert_eq!(merged.drives.len(), 1);
    }

    #[test]
    fn nothing_saved_is_the_first_run_and_a_saved_profile_reads_back() {
        let (s, dir) = store();
        assert_eq!(s.load().unwrap(), None);
        assert!(!s.path().exists(), "loading writes nothing");
        let p = merge(None, vec![build(facts('G', "DVDROM DUD1N"))]);
        s.save(&p).unwrap();
        assert_eq!(s.load().unwrap(), Some(p));
        assert!(!dir.join("drives.json.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_or_unknown_file_is_an_error_and_is_left_alone() {
        let (s, dir) = store();
        fs::create_dir_all(&dir).unwrap();
        for bad in [
            "not json",
            r#"{"schema_version":"9.9","drives":[]}"#,
            r#"{"schema_version":"1.0","drives":[],"extra":1}"#,
        ] {
            fs::write(s.path(), bad).unwrap();
            assert!(s.load().is_err(), "{bad}");
            assert_eq!(
                fs::read_to_string(s.path()).unwrap(),
                bad,
                "must be untouched"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn setting_an_offset_saves_it_and_a_bad_one_changes_nothing() {
        let (s, dir) = store();
        let p = merge(None, vec![build(facts('G', "DVDROM DUD1N"))]);
        let key = p.drives[0].key.clone();
        s.save(&p).unwrap();
        let saved = s.set_offset(&key, Some(6)).unwrap();
        assert_eq!(saved.find(&key).unwrap().offset, Some(6));
        assert_eq!(
            s.load().unwrap().unwrap().find(&key).unwrap().offset,
            Some(6)
        );
        assert!(s.set_offset(&key, Some(MAX_OFFSET_SAMPLES + 1)).is_err());
        assert!(s.set_offset("no such drive", Some(1)).is_err());
        assert_eq!(
            s.load().unwrap().unwrap().find(&key).unwrap().offset,
            Some(6)
        );
        let cleared = s.set_offset(&key, None).unwrap();
        assert_eq!(cleared.find(&key).unwrap().offset, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn setting_an_offset_before_any_profile_exists_says_so() {
        let (s, _dir) = store();
        assert!(s
            .set_offset("k", Some(1))
            .unwrap_err()
            .contains("no drive profile"));
    }

    #[test]
    fn a_disc_check_is_recorded_for_the_drive() {
        let (s, dir) = store();
        let p = merge(None, vec![build(facts('G', "DVDROM DUD1N"))]);
        let key = p.drives[0].key.clone();
        s.save(&p).unwrap();
        s.record_disc_check(
            &key,
            DiscCheck {
                status: "toc_read".into(),
                detail: "3 audio tracks".into(),
                checked_utc: Some("2026-11-06T21:00:00Z".into()),
            },
        )
        .unwrap();
        let got = s.load().unwrap().unwrap();
        assert_eq!(got.find(&key).unwrap().disc_check.status, "toc_read");
        // No file, no drive in it: nothing happens and nothing is created.
        let (empty, dir2) = store();
        empty.record_disc_check("k", DiscCheck::pending()).unwrap();
        assert!(!empty.path().exists());
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[test]
    fn the_file_holds_no_disc_title_no_contact_and_no_person() {
        let p = merge(None, vec![build(facts('G', "DVDROM DUD1N"))]);
        let text = p.to_json().to_string();
        for word in ["contact", "example.org", "album", "artist", "C:\\"] {
            assert!(!text.contains(word), "{word} in {text}");
        }
    }
}
