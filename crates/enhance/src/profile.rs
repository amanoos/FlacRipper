//! Sound profiles: what to do to the audio, as a small JSON file. (The program's *drive* profiles
//! are something else.) A file is read strictly: an unknown, repeated or missing key, a wrong
//! type or a value out of range is an error that names the field, never silently repaired.

use std::fs;
use std::path::Path;

use flac_output::BitDepth;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const PROFILE_SCHEMA_VERSION: u64 = 1;
pub const MAX_BANDS: usize = 10;
/// The highest sample peak a processed disc is allowed before dither.
pub const CEILING_DBFS: f64 = -1.0;

const MAX_ID_CHARS: usize = 40;
const MAX_NAME_CHARS: usize = 80;
/// Far more than a profile with ten bands needs.
const MAX_FILE_BYTES: u64 = 64 * 1024;

const TOTAL_GAIN_DB: (f64, f64) = (-24.0, 12.0);
const BAND_GAIN_DB: (f64, f64) = (-12.0, 12.0);
const FREQUENCY_HZ: (f64, f64) = (20.0, 20_000.0);
const Q: (f64, f64) = (0.1, 10.0);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    #[error("cannot read the file: {0}")]
    Io(String),
    /// Not JSON, or an unknown, repeated or missing key.
    #[error("not a valid sound profile: {0}")]
    Format(String),
    #[error("{field}: {problem}")]
    Field { field: String, problem: String },
}

fn bad(field: impl Into<String>, problem: impl Into<String>) -> ProfileError {
    ProfileError::Field {
        field: field.into(),
        problem: problem.into(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
    BandPass,
}

impl Filter {
    const ALL: [Filter; 7] = [
        Filter::Peaking,
        Filter::LowShelf,
        Filter::HighShelf,
        Filter::LowPass,
        Filter::HighPass,
        Filter::Notch,
        Filter::BandPass,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Filter::Peaking => "peaking",
            Filter::LowShelf => "low_shelf",
            Filter::HighShelf => "high_shelf",
            Filter::LowPass => "low_pass",
            Filter::HighPass => "high_pass",
            Filter::Notch => "notch",
            Filter::BandPass => "band_pass",
        }
    }

    /// Whether the filter boosts or cuts by a gain. The others have none, so at 0 dB they still
    /// change the audio.
    pub fn has_gain(self) -> bool {
        matches!(self, Filter::Peaking | Filter::LowShelf | Filter::HighShelf)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Band {
    #[serde(rename = "type")]
    pub filter: Filter,
    pub frequency_hz: f64,
    /// 0 for a filter without a gain.
    pub gain_db: f64,
    pub q: f64,
}

/// A checked profile. Serialised, it is itself a valid profile file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profile {
    pub schema_version: u64,
    pub id: String,
    pub name: String,
    pub input_gain_db: f64,
    /// Applied in this order.
    pub eq: Vec<Band>,
    pub output_gain_db: f64,
}

/// The file's keys, with values still unchecked so that an error can name its field.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    #[allow(dead_code)] // checked before the other keys, see `parse`
    schema_version: Value,
    id: Value,
    name: Value,
    input_gain_db: Value,
    #[serde(deserialize_with = "raw_bands")]
    eq: Vec<RawBand>,
    output_gain_db: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBand {
    #[serde(rename = "type")]
    filter: Value,
    frequency_hz: Value,
    gain_db: Option<Value>,
    q: Value,
}

fn raw_bands<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<RawBand>, D::Error> {
    Vec::deserialize(d).map_err(|e| serde::de::Error::custom(format!("eq: {e}")))
}

fn text(field: &str, value: &Value) -> Result<String, ProfileError> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| bad(field, "must be text"))
}

fn number(field: &str, value: &Value, (low, high): (f64, f64)) -> Result<f64, ProfileError> {
    let n = value
        .as_f64()
        .ok_or_else(|| bad(field, "must be a number"))?;
    if !(low..=high).contains(&n) {
        return Err(bad(field, format!("{n} is not between {low} and {high}")));
    }
    // -0 and 0 are the same setting and must not give two configuration hashes.
    Ok(n + 0.0)
}

impl RawBand {
    fn check(&self, index: usize) -> Result<Band, ProfileError> {
        let field = |name: &str| format!("eq[{index}].{name}");
        let wanted = text(&field("type"), &self.filter)?;
        let filter = Filter::ALL
            .into_iter()
            .find(|f| f.name() == wanted)
            .ok_or_else(|| {
                let known = Filter::ALL.map(Filter::name).join(", ");
                bad(field("type"), format!("\"{wanted}\" is not one of {known}"))
            })?;
        let gain_field = field("gain_db");
        let gain_db = match &self.gain_db {
            Some(v) => number(&gain_field, v, BAND_GAIN_DB)?,
            None if filter.has_gain() => {
                return Err(bad(gain_field, format!("a {wanted} band needs a gain")))
            }
            None => 0.0,
        };
        if !filter.has_gain() && gain_db != 0.0 {
            return Err(bad(
                gain_field,
                format!("a {wanted} band has no gain; leave it out"),
            ));
        }
        Ok(Band {
            filter,
            frequency_hz: number(&field("frequency_hz"), &self.frequency_hz, FREQUENCY_HZ)?,
            gain_db,
            q: number(&field("q"), &self.q, Q)?,
        })
    }
}

/// The id becomes part of a folder name, so only characters that are safe there.
fn check_id(value: &Value) -> Result<String, ProfileError> {
    let id = text("id", value)?;
    let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if id.is_empty() || id.len() > MAX_ID_CHARS || !id.chars().all(safe) {
        return Err(bad(
            "id",
            format!("must be 1 to {MAX_ID_CHARS} of the characters a-z, 0-9 and -"),
        ));
    }
    Ok(id)
}

fn check_name(value: &Value) -> Result<String, ProfileError> {
    let name = text("name", value)?;
    if name.trim().is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(bad(
            "name",
            format!("must be one line of 1 to {MAX_NAME_CHARS} characters"),
        ));
    }
    Ok(name)
}

impl Profile {
    /// Read and check the text of a profile file.
    pub fn parse(json: &str) -> Result<Profile, ProfileError> {
        // Some Windows editors put a byte-order mark first.
        let json = json.strip_prefix('\u{feff}').unwrap_or(json);
        let format = |e: serde_json::Error| ProfileError::Format(e.to_string());
        // The version first: a later format may have keys this program does not know.
        let any: Value = serde_json::from_str(json).map_err(format)?;
        match any.get("schema_version") {
            Some(v) if v.as_u64() == Some(PROFILE_SCHEMA_VERSION) => {}
            Some(v) => {
                return Err(bad(
                    "schema_version",
                    format!("this program reads version {PROFILE_SCHEMA_VERSION}, not {v}"),
                ))
            }
            None => return Err(bad("schema_version", "is missing")),
        }
        let raw: RawProfile = serde_json::from_str(json).map_err(format)?;
        if raw.eq.len() > MAX_BANDS {
            return Err(bad(
                "eq",
                format!("{} bands; at most {MAX_BANDS} are allowed", raw.eq.len()),
            ));
        }
        Ok(Profile {
            schema_version: PROFILE_SCHEMA_VERSION,
            id: check_id(&raw.id)?,
            name: check_name(&raw.name)?,
            input_gain_db: number("input_gain_db", &raw.input_gain_db, TOTAL_GAIN_DB)?,
            eq: raw
                .eq
                .iter()
                .enumerate()
                .map(|(i, band)| band.check(i))
                .collect::<Result<_, _>>()?,
            output_gain_db: number("output_gain_db", &raw.output_gain_db, TOTAL_GAIN_DB)?,
        })
    }

    /// True when the profile changes nothing: it is then treated exactly like Reference.
    pub fn is_neutral(&self) -> bool {
        self.input_gain_db == 0.0
            && self.output_gain_db == 0.0
            && self
                .eq
                .iter()
                .all(|b| b.filter.has_gain() && b.gain_db == 0.0)
    }
}

fn band(filter: Filter, frequency_hz: f64, gain_db: f64, q: f64) -> Band {
    Band {
        filter,
        frequency_hz,
        gain_db,
        q,
    }
}

/// Reference, Warm and Detail. The owner approved the last two by ear (2026-12-28).
pub fn built_in_profiles() -> Vec<Profile> {
    let profile = |id: &str, name: &str, input_gain_db, eq| Profile {
        schema_version: PROFILE_SCHEMA_VERSION,
        id: id.into(),
        name: name.into(),
        input_gain_db,
        eq,
        output_gain_db: 0.0,
    };
    vec![
        profile("reference", "Reference", 0.0, vec![]),
        profile(
            "warm",
            "Warm",
            -3.0,
            vec![
                band(Filter::LowShelf, 80.0, 1.0, 0.7),
                band(Filter::Peaking, 250.0, 0.5, 1.0),
                band(Filter::HighShelf, 8000.0, 0.5, 0.7),
            ],
        ),
        profile(
            "detail",
            "Detail",
            0.0,
            vec![
                band(Filter::Peaking, 3000.0, 1.0, 0.8),
                band(Filter::HighShelf, 9000.0, 1.5, 0.7),
            ],
        ),
    ]
}

/// One line of the list of profiles.
#[derive(Debug, Clone, PartialEq)]
pub struct ListedProfile {
    /// The file's name; `None` for a built-in profile.
    pub file: Option<String>,
    pub profile: Result<Profile, ProfileError>,
}

/// The built-in profiles, then every `.json` file in `dir` by name. A file that cannot be used is
/// listed with the reason, never left out. No such folder means no profiles of one's own.
pub fn list_profiles(dir: &Path) -> Vec<ListedProfile> {
    let built_in = built_in_profiles();
    let reserved: Vec<String> = built_in.iter().map(|p| p.id.clone()).collect();
    let mut list: Vec<ListedProfile> = built_in
        .into_iter()
        .map(|p| ListedProfile {
            file: None,
            profile: Ok(p),
        })
        .collect();

    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return list,
        Err(e) => {
            list.push(ListedProfile {
                file: Some(name_of(dir)),
                profile: Err(ProfileError::Io(e.to_string())),
            });
            return list;
        }
    };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();

    let mut taken: Vec<(String, String)> = Vec::new();
    for path in files {
        let file = name_of(&path);
        let profile = read_file(&path).and_then(|p| {
            if reserved.contains(&p.id) {
                return Err(bad("id", format!("\"{}\" is a built-in profile", p.id)));
            }
            if let Some((_, other)) = taken.iter().find(|(id, _)| *id == p.id) {
                return Err(bad(
                    "id",
                    format!("\"{}\" is already used by {other}", p.id),
                ));
            }
            taken.push((p.id.clone(), file.clone()));
            Ok(p)
        });
        list.push(ListedProfile {
            file: Some(file),
            profile,
        });
    }
    list
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_file(path: &Path) -> Result<Profile, ProfileError> {
    let io = |e: std::io::Error| ProfileError::Io(e.to_string());
    let size = fs::metadata(path).map_err(io)?.len();
    if size > MAX_FILE_BYTES {
        return Err(ProfileError::Io(format!(
            "{size} bytes is too large for a sound profile"
        )));
    }
    Profile::parse(&fs::read_to_string(path).map_err(io)?)
}

/// SHA-256 of everything that decides the audio: the profile's processing, the output depth, the
/// peak ceiling and the kind of dither. The profile's id and name are left out, so renaming a
/// profile neither changes the hash nor, through the dither seed, the audio.
pub fn config_hash(profile: &Profile, bits: BitDepth, ceiling_dbfs: f64) -> String {
    let mut canonical = format!(
        "flacripper-dsp-config 1\nbits {}\nceiling_dbfs {ceiling_dbfs}\ndither tpdf\n\
         input_gain_db {}\n",
        bits.bits(),
        profile.input_gain_db
    );
    for b in &profile.eq {
        canonical.push_str(&format!(
            "eq {} {} {} {}\n",
            b.filter.name(),
            b.frequency_hz,
            b.gain_db,
            b.q
        ));
    }
    canonical.push_str(&format!("output_gain_db {}\n", profile.output_gain_db));
    Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
