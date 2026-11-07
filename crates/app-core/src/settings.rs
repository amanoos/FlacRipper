//! The few settings the desktop app keeps between runs: where the output goes and the contact
//! MusicBrainz asks every program to give. They live in one file, `settings.json`, beside the
//! program (see `portable`), so the folder can be moved or deleted as a whole.
//!
//! The contact is written here and nowhere else: never in a rip log, a summary, an album file or
//! anything next to the output. The file is read strictly (unknown keys and wrong types are
//! errors, never silently dropped) and written whole, through a temporary file, so a crash
//! cannot leave half of it.

use std::fs;
use std::path::{Path, PathBuf};

use musicbrainz_fetch::Contact;
use serde_json::{json, Value};

use crate::portable;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// An absolute folder; everything the app writes goes under it.
    pub out_dir: String,
    /// Who MusicBrainz may contact about this program, as `Contact` accepts it.
    pub contact: Option<String>,
}

impl Settings {
    /// The contact that goes in the User-Agent of a request: the one saved here as an override,
    /// otherwise the built-in project page. MusicBrainz needs no registration. A saved contact
    /// that is unusable is an error, never silently replaced.
    pub fn effective_contact(&self) -> Result<Contact, String> {
        match &self.contact {
            None => Ok(Contact::project()),
            Some(saved) => Contact::new(saved)
                .map_err(|e| format!("the saved contact is not usable: {e}. Nothing was sent.")),
        }
    }
}

/// A change to the settings. `None` leaves a field as it is; an empty contact clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    pub out_dir: Option<String>,
    pub contact: Option<String>,
}

pub struct SettingsStore {
    path: PathBuf,
    default_out_dir: String,
}

/// `settings.json` in the folder the program runs from, or `FLACRIPPER_SETTINGS` when set (kept
/// for tests and for the hardware checks that must not touch the real file).
pub fn default_path() -> PathBuf {
    if let Some(p) = std::env::var_os("FLACRIPPER_SETTINGS") {
        return PathBuf::from(p);
    }
    portable::settings_path_in(&portable::app_dir())
}

/// `Rips` in the folder the program runs from, the output folder used until the user chooses
/// another. Always a full path, which the settings require.
pub fn default_out_dir() -> String {
    default_out_dir_in(&portable::app_dir())
}

fn default_out_dir_in(app_dir: &Path) -> String {
    let dir = portable::rips_dir_in(app_dir);
    let full = if dir.is_absolute() {
        dir
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&dir))
            .unwrap_or(dir)
    };
    // `.\Rips` reads better as `Rips` under the current folder.
    full.components()
        .filter(|c| !matches!(c, std::path::Component::CurDir))
        .collect::<PathBuf>()
        .to_string_lossy()
        .into_owned()
}

fn check_out_dir(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("the output folder is empty".to_string());
    }
    if text.chars().any(char::is_control) {
        return Err("the output folder may not contain control characters".to_string());
    }
    if text.chars().count() > 240 {
        return Err("the output folder path is too long".to_string());
    }
    if !Path::new(text).is_absolute() {
        return Err("the output folder must be a full path such as D:\\Music".to_string());
    }
    Ok(())
}

fn check_contact(text: &str) -> Result<(), String> {
    Contact::new(text)
        .map(|_| ())
        .map_err(|e| format!("the contact is not usable: {e}"))
}

/// Read a settings file's text. Strict: only `out_dir` and `contact`, both strings (the contact
/// may be null).
pub fn parse(text: &str, default_out: &str) -> Result<Settings, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("the settings file is not JSON: {e}"))?;
    let Value::Object(object) = value else {
        return Err("the settings file is not a JSON object".to_string());
    };
    if let Some(k) = object
        .keys()
        .find(|k| !["out_dir", "contact"].contains(&k.as_str()))
    {
        return Err(format!("the settings file has an unknown key {k:?}"));
    }
    let out_dir = match object.get("out_dir") {
        None => default_out.to_string(),
        Some(Value::String(s)) => {
            check_out_dir(s)?;
            s.clone()
        }
        Some(_) => return Err("out_dir must be a string".to_string()),
    };
    let contact = match object.get("contact") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            check_contact(s)?;
            Some(s.clone())
        }
        Some(_) => return Err("contact must be a string or null".to_string()),
    };
    Ok(Settings { out_dir, contact })
}

pub fn render(settings: &Settings) -> String {
    let mut text = serde_json::to_string_pretty(&json!({
        "out_dir": settings.out_dir,
        "contact": settings.contact,
    }))
    .expect("settings always serialize");
    text.push('\n');
    text
}

impl SettingsStore {
    pub fn new(path: PathBuf, default_out_dir: String) -> Self {
        Self {
            path,
            default_out_dir,
        }
    }

    pub fn standard() -> Self {
        Self::new(default_path(), default_out_dir())
    }

    /// The saved settings, or the defaults when nothing has been saved. A file that cannot be
    /// read is an error to show, never silently replaced by defaults.
    pub fn load(&self) -> Result<Settings, String> {
        match fs::read_to_string(&self.path) {
            Ok(text) => parse(&text, &self.default_out_dir),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings {
                out_dir: self.default_out_dir.clone(),
                contact: None,
            }),
            Err(e) => Err(format!("cannot read {}: {e}", self.path.display())),
        }
    }

    /// Apply a change, check it, save it, and return the result. Nothing is written when any
    /// part of the change is refused.
    pub fn update(&self, change: &Update) -> Result<Settings, String> {
        let mut settings = self.load()?;
        if let Some(dir) = &change.out_dir {
            check_out_dir(dir)?;
            settings.out_dir = dir.clone();
        }
        if let Some(contact) = &change.contact {
            if contact.trim().is_empty() {
                settings.contact = None;
            } else {
                check_contact(contact)?;
                settings.contact = Some(contact.clone());
            }
        }
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, render(&settings))
            .and_then(|()| fs::rename(&temporary, &self.path))
            .map_err(|e| format!("cannot save {}: {e}", self.path.display()))?;
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);
    const CONTACT: &str = "Test User, https://example.org/test";
    const OUT: &str = "C:\\Music\\FlacRipper";

    fn store() -> (SettingsStore, PathBuf) {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("flacripper-settings-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("FlacRipper").join("settings.json");
        (SettingsStore::new(path, OUT.to_string()), dir)
    }

    #[test]
    fn with_no_saved_contact_the_projects_page_is_used_and_a_saved_one_overrides_it() {
        let none = Settings {
            out_dir: OUT.to_string(),
            contact: None,
        };
        assert_eq!(none.effective_contact().unwrap(), Contact::project());
        let own = Settings {
            contact: Some(CONTACT.to_string()),
            ..none.clone()
        };
        assert_eq!(own.effective_contact().unwrap().as_str(), CONTACT);
        let bad = Settings {
            contact: Some("just a name".to_string()),
            ..none
        };
        assert!(bad.effective_contact().unwrap_err().contains("not usable"));
    }

    #[test]
    fn the_default_output_folder_is_rips_beside_the_program_and_is_a_full_path() {
        let d = default_out_dir_in(Path::new("D:\\Portable\\FlacRipper"));
        assert_eq!(d, "D:\\Portable\\FlacRipper\\Rips");
        assert!(check_out_dir(&d).is_ok());
        let relative = default_out_dir_in(Path::new("."));
        assert!(Path::new(&relative).is_absolute(), "{relative}");
        assert!(relative.ends_with("Rips"), "{relative}");
        assert!(check_out_dir(&relative).is_ok());
    }

    #[test]
    fn nothing_saved_gives_the_defaults_and_writes_nothing() {
        let (s, dir) = store();
        let got = s.load().unwrap();
        assert_eq!(got.out_dir, OUT);
        assert_eq!(got.contact, None);
        assert!(!dir.exists());
    }

    #[test]
    fn an_update_is_saved_and_read_back() {
        let (s, dir) = store();
        let saved = s
            .update(&Update {
                out_dir: Some("D:\\Rips".into()),
                contact: Some(CONTACT.into()),
            })
            .unwrap();
        assert_eq!(saved.out_dir, "D:\\Rips");
        assert_eq!(s.load().unwrap(), saved);
        // A change to one field keeps the other.
        let again = s
            .update(&Update {
                out_dir: Some("E:\\Rips".into()),
                contact: None,
            })
            .unwrap();
        assert_eq!(again.contact.as_deref(), Some(CONTACT));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_contact_clears_it() {
        let (s, dir) = store();
        s.update(&Update {
            out_dir: None,
            contact: Some(CONTACT.into()),
        })
        .unwrap();
        let cleared = s
            .update(&Update {
                out_dir: None,
                contact: Some("  ".into()),
            })
            .unwrap();
        assert_eq!(cleared.contact, None);
        assert!(s.load().unwrap().contact.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_change_writes_nothing() {
        let (s, dir) = store();
        for bad in [
            Update {
                out_dir: Some("relative\\folder".into()),
                contact: None,
            },
            Update {
                out_dir: Some(String::new()),
                contact: None,
            },
            Update {
                out_dir: Some("C:\\a\nb".into()),
                contact: None,
            },
            Update {
                out_dir: None,
                contact: Some("no way to reach me".into()),
            },
            Update {
                out_dir: None,
                contact: Some("Name, https://example.org\r\nX-Evil: 1".into()),
            },
            // One good field does not rescue a bad one.
            Update {
                out_dir: Some("D:\\Rips".into()),
                contact: Some("nonsense".into()),
            },
        ] {
            assert!(s.update(&bad).is_err(), "{bad:?}");
        }
        assert!(!dir.exists(), "a refused change must leave no file");
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_reset() {
        for (i, text) in [
            "not json",
            "[]",
            r#"{"out_dir": 5}"#,
            r#"{"contact": 5}"#,
            r#"{"out_dir": "relative"}"#,
            r#"{"extra": 1}"#,
            r#"{"contact": "no way to reach me"}"#,
        ]
        .iter()
        .enumerate()
        {
            let (s, dir) = store();
            fs::create_dir_all(s.path.parent().unwrap()).unwrap();
            fs::write(&s.path, text).unwrap();
            assert!(s.load().is_err(), "case {i}: {text}");
            assert!(
                s.update(&Update::default()).is_err(),
                "case {i} was overwritten"
            );
            assert_eq!(fs::read_to_string(&s.path).unwrap(), *text);
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_file_holds_only_the_two_settings() {
        let (s, dir) = store();
        s.update(&Update {
            out_dir: Some("D:\\Rips".into()),
            contact: Some(CONTACT.into()),
        })
        .unwrap();
        let value: Value = serde_json::from_str(&fs::read_to_string(&s.path).unwrap()).unwrap();
        let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["contact", "out_dir"]);
        // No temporary file is left behind.
        let leftovers: Vec<_> = fs::read_dir(s.path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(leftovers.len(), 1, "{leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
