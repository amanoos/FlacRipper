//! How long a rip will take, worked out before it starts from the disc itself and from what this
//! drive did on earlier rips.
//!
//! A secure rip reads every sector at least twice, then encodes and checks a FLAC file per track
//! and, if asked, scans the sub-channel. The work comes from the disc's table of contents.
//!
//! **Reading is not at a constant rate.** A CD's spiral gets longer per turn towards the outside,
//! and a drive that spins at constant angular speed reads faster there. Measured on an HP DUD1N
//! (2026-11-04) over three tracks of one disc: 390, 509 and 567 sectors per second, and a rate
//! per millimetre of radius that is the same to within 1% (11.9 to 12.05) once the radius is
//! taken from the sector number. So the estimate integrates over the disc's own sector ranges:
//! where the audio sits on the disc matters, a short disc and a long one are not in proportion,
//! and a drive's whole speed is one number, its rate per millimetre of radius. A drive that reads
//! at constant speed would not fit this shape; its history calibrates the average and the live
//! estimate corrects the rest.
//!
//! An estimate is for a clean disc: the sectors that will need re-reading cannot be known
//! beforehand, and a scratched disc takes longer. The estimate never changes what the rip does.

use std::fs;
use std::path::PathBuf;

use serde_json::{json, Value};

/// Bytes of audio in one CD sector.
pub const SECTOR_BYTES: f64 = 2352.0;
/// A CD at 1x delivers this many sectors per second.
pub const SECTORS_PER_SECOND_1X: f64 = 75.0;
/// How many clean rips are remembered per drive.
pub const HISTORY_SAMPLES: usize = 5;

/// Where the audio starts on a CD, in millimetres from the centre.
pub const INNER_RADIUS_MM: f64 = 25.0;
/// The spiral's area growth per sector, in square millimetres: from the standard's start radius
/// of 25 mm to 58 mm at the end of a 74-minute (333,000-sector) disc.
pub const AREA_PER_SECTOR_MM2: f64 = (58.0 * 58.0 - 25.0 * 25.0) / 333_000.0;

/// The radius, in millimetres, at which this sector lies.
pub fn radius_mm(lba: f64) -> f64 {
    (INNER_RADIUS_MM * INNER_RADIUS_MM + AREA_PER_SECTOR_MM2 * lba.max(0.0)).sqrt()
}

/// Seconds for one pass over sectors `start..end` at `rate_per_mm` (sectors per second per
/// millimetre of radius): the integral of 1 / (rate_per_mm * radius) over the sectors.
pub fn pass_seconds(start: u32, end: u32, rate_per_mm: f64) -> f64 {
    if end <= start {
        return 0.0;
    }
    2.0 * (radius_mm(f64::from(end)) - radius_mm(f64::from(start)))
        / (AREA_PER_SECTOR_MM2 * rate_per_mm)
}

/// What a drive and this computer did, as speeds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Throughput {
    /// Sectors per second per millimetre of radius while reading (counting every read).
    pub read_rate_per_mm: f64,
    /// Bytes of audio encoded to FLAC, decoded again and checked, per second.
    pub encode_bytes_per_sec: f64,
    /// Seconds the sub-channel scan takes for each track.
    pub scan_seconds_per_track: f64,
}

/// Typical figures for a drive with no history. Measured on one drive (the HP DUD1N: 12.0
/// sectors per second per mm while reading, about 10 MB/s to encode and check, 2 s per track to
/// scan); the round numbers used here are a little below that so that an unknown drive is more
/// likely to finish early than late.
pub fn typical() -> Throughput {
    Throughput {
        read_rate_per_mm: 10.0,
        encode_bytes_per_sec: 9.0e6,
        scan_seconds_per_track: 2.5,
    }
}

/// Where the speeds came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// The median of this many earlier clean rips on this drive.
    History { samples: usize },
    /// No history: the typical figures.
    Typical,
}

impl Basis {
    /// The basis in words, for the person.
    pub fn words(self) -> String {
        match self {
            Basis::History { samples } => format!(
                "based on this drive's last {samples} rip{}",
                if samples == 1 { "" } else { "s" }
            ),
            Basis::Typical => "typical speed; this drive has no history yet".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    /// Audio sectors to rip.
    pub sectors: u32,
    pub read_seconds: f64,
    pub encode_seconds: f64,
    pub scan_seconds: f64,
    pub total_seconds: f64,
    pub basis: Basis,
}

/// The time to rip the audio at these sector ranges (`start..end` each, read twice), with or
/// without the sub-channel scan.
pub fn estimate(ranges: &[(u32, u32)], scan: bool, speeds: &Throughput, basis: Basis) -> Estimate {
    let sectors: u32 = ranges.iter().map(|&(s, e)| e.saturating_sub(s)).sum();
    let read_seconds: f64 = ranges
        .iter()
        .map(|&(s, e)| 2.0 * pass_seconds(s, e, speeds.read_rate_per_mm))
        .sum();
    let encode_seconds = f64::from(sectors) * SECTOR_BYTES / speeds.encode_bytes_per_sec;
    let scan_seconds = if scan {
        speeds.scan_seconds_per_track * ranges.len() as f64
    } else {
        0.0
    };
    Estimate {
        sectors,
        read_seconds,
        encode_seconds,
        scan_seconds,
        total_seconds: read_seconds + encode_seconds + scan_seconds,
        basis,
    }
}

/// The audio tracks of a disc as sector ranges (`start..end`), from its table of contents. Data
/// tracks are left out.
pub fn audio_ranges(toc: &drive_discovery::Toc) -> Vec<(u32, u32)> {
    toc.tracks
        .iter()
        .filter(|t| t.is_audio)
        .filter_map(|t| t.length_sectors.map(|n| (t.lba_start, t.lba_start + n)))
        .collect()
}

/// The audio tracks as `(track number, start, end)` in disc order.
pub fn audio_tracks(toc: &drive_discovery::Toc) -> Vec<(u8, u32, u32)> {
    toc.tracks
        .iter()
        .filter(|t| t.is_audio)
        .filter_map(|t| {
            t.length_sectors
                .map(|n| (t.number, t.lba_start, t.lba_start + n))
        })
        .collect()
}

/// A CD-speed multiple ("8.2x") for a read rate in sectors per second.
pub fn speed_x(sectors_per_sec: f64) -> f64 {
    sectors_per_sec / SECTORS_PER_SECOND_1X
}

/// The rate per millimetre that explains a measured read: these ranges were each read `passes`
/// times in `read_seconds` altogether.
pub fn rate_per_mm_from(ranges: &[(u32, u32)], passes: u32, read_seconds: f64) -> f64 {
    let travelled: f64 = ranges
        .iter()
        .map(|&(s, e)| radius_mm(f64::from(e)) - radius_mm(f64::from(s)))
        .sum();
    2.0 * f64::from(passes) * travelled / (AREA_PER_SECTOR_MM2 * read_seconds)
}

// ---- the history of earlier rips ----

/// What one clean rip measured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub read_rate_per_mm: f64,
    pub encode_bytes_per_sec: f64,
    /// Absent when that rip did not scan the sub-channel.
    pub scan_seconds_per_track: Option<f64>,
}

impl Sample {
    /// A sample is believed only if every figure is a sensible number: a stalled or absurd
    /// measurement must not spoil later estimates.
    pub fn is_sane(&self) -> bool {
        let ok = |v: f64, lo: f64, hi: f64| v.is_finite() && v >= lo && v <= hi;
        ok(self.read_rate_per_mm, 0.5, 5000.0)
            && ok(self.encode_bytes_per_sec, 1.0e5, 1.0e10)
            && self
                .scan_seconds_per_track
                .is_none_or(|s| ok(s, 0.01, 600.0))
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// The speeds to use from earlier samples, and how many there were. With none: the typical
/// figures. A missing scan time falls back to the typical one.
pub fn throughput_from(samples: &[Sample]) -> (Throughput, Basis) {
    if samples.is_empty() {
        return (typical(), Basis::Typical);
    }
    let scans: Vec<f64> = samples
        .iter()
        .filter_map(|s| s.scan_seconds_per_track)
        .collect();
    (
        Throughput {
            read_rate_per_mm: median(samples.iter().map(|s| s.read_rate_per_mm).collect()),
            encode_bytes_per_sec: median(samples.iter().map(|s| s.encode_bytes_per_sec).collect()),
            scan_seconds_per_track: if scans.is_empty() {
                typical().scan_seconds_per_track
            } else {
                median(scans)
            },
        },
        Basis::History {
            samples: samples.len(),
        },
    )
}

/// The drive a history belongs to: model and firmware, so a different firmware starts fresh.
pub fn drive_key(vendor: &str, product: &str, revision: &str) -> String {
    let clean = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "{} | {} | {}",
        clean(vendor),
        clean(product),
        clean(revision)
    )
}

/// `%APPDATA%\FlacRipper\history.json`, next to the settings (or `FLACRIPPER_HISTORY` when set).
pub fn default_history_path() -> PathBuf {
    if let Some(p) = std::env::var_os("FLACRIPPER_HISTORY") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FlacRipper").join("history.json")
}

/// The history file: for each drive, its last few clean rips' speeds. Numbers and the drive's
/// model name only; nothing about any disc, file or person. Read strictly, and a damaged file is
/// an error to show, never silently replaced.
pub struct History {
    path: PathBuf,
}

const FIELDS: [&str; 3] = [
    "read_rate_per_mm",
    "encode_bytes_per_sec",
    "scan_seconds_per_track",
];

fn sample_json(s: &Sample) -> Value {
    json!({
        "read_rate_per_mm": s.read_rate_per_mm,
        "encode_bytes_per_sec": s.encode_bytes_per_sec,
        "scan_seconds_per_track": s.scan_seconds_per_track,
    })
}

fn parse_sample(v: &Value) -> Result<Sample, String> {
    let Value::Object(o) = v else {
        return Err("a history sample is not an object".to_string());
    };
    if let Some(k) = o.keys().find(|k| !FIELDS.contains(&k.as_str())) {
        return Err(format!("a history sample has an unknown field {k:?}"));
    }
    let number = |key: &str| {
        o.get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("a history sample needs a number for {key}"))
    };
    let sample = Sample {
        read_rate_per_mm: number("read_rate_per_mm")?,
        encode_bytes_per_sec: number("encode_bytes_per_sec")?,
        scan_seconds_per_track: match o.get("scan_seconds_per_track") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_f64()
                    .ok_or("scan_seconds_per_track must be a number or null")?,
            ),
        },
    };
    if !sample.is_sane() {
        return Err("a history sample has a figure outside the believable range".to_string());
    }
    Ok(sample)
}

type Drives = std::collections::BTreeMap<String, Vec<Sample>>;

impl History {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn standard() -> Self {
        Self::new(default_history_path())
    }

    /// Where the history is kept.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    fn read_all(&self) -> Result<Drives, String> {
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Drives::new()),
            Err(e) => return Err(format!("cannot read {}: {e}", self.path.display())),
        };
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| format!("the history file is not JSON: {e}"))?;
        let Value::Object(root) = value else {
            return Err("the history file is not a JSON object".to_string());
        };
        if let Some(k) = root.keys().find(|k| k.as_str() != "drives") {
            return Err(format!("the history file has an unknown key {k:?}"));
        }
        let Some(Value::Object(drives)) = root.get("drives") else {
            return Err("the history file needs a drives object".to_string());
        };
        let mut out = Drives::new();
        for (key, list) in drives {
            let Value::Array(items) = list else {
                return Err(format!("the history for {key:?} is not a list"));
            };
            out.insert(
                key.clone(),
                items.iter().map(parse_sample).collect::<Result<_, _>>()?,
            );
        }
        Ok(out)
    }

    /// The speeds to use for this drive, and where they came from.
    pub fn throughput(&self, drive: &str) -> Result<(Throughput, Basis), String> {
        let all = self.read_all()?;
        Ok(throughput_from(all.get(drive).map_or(&[][..], |v| &v[..])))
    }

    /// Remember one clean rip. A sample that is not believable is not stored (false). Only the
    /// last few samples per drive are kept.
    pub fn record(&self, drive: &str, sample: Sample) -> Result<bool, String> {
        if !sample.is_sane() {
            return Ok(false);
        }
        let mut all = self.read_all()?;
        let list = all.entry(drive.to_string()).or_default();
        list.push(sample);
        if list.len() > HISTORY_SAMPLES {
            list.drain(..list.len() - HISTORY_SAMPLES);
        }
        let drives: serde_json::Map<String, Value> = all
            .iter()
            .map(|(k, v)| (k.clone(), Value::Array(v.iter().map(sample_json).collect())))
            .collect();
        let mut text = serde_json::to_string_pretty(&json!({ "drives": drives }))
            .expect("history always serializes");
        text.push('\n');
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, text)
            .and_then(|()| fs::rename(&temporary, &self.path))
            .map_err(|e| format!("cannot save {}: {e}", self.path.display()))?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// The three tracks of the disc timed on the DUD1N, as sector ranges.
    const BEETHOVEN: [(u32, u32); 3] = [(33, 119_773), (119_773, 171_105), (171_105, 217_340)];

    fn history() -> (History, PathBuf) {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir =
            std::env::temp_dir().join(format!("flacripper-history-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (
            History::new(dir.join("FlacRipper").join("history.json")),
            dir,
        )
    }

    fn sample(rate: f64) -> Sample {
        Sample {
            read_rate_per_mm: rate,
            encode_bytes_per_sec: 10.0e6,
            scan_seconds_per_track: Some(2.0),
        }
    }

    fn speeds(rate: f64) -> Throughput {
        Throughput {
            read_rate_per_mm: rate,
            encode_bytes_per_sec: 10.0e6,
            scan_seconds_per_track: 2.0,
        }
    }

    #[test]
    fn the_model_reproduces_what_was_measured_on_a_real_disc() {
        // E0 (2026-11-04, DUD1N, Beethoven disc): the three tracks took 202 s, 163 s and 613 s to
        // read twice (track 2, 3, 1), 978 s in all, and the rate per mm came out 11.9 to 12.05.
        let c = 12.0;
        let seconds = |r: (u32, u32)| 2.0 * pass_seconds(r.0, r.1, c);
        assert!(
            (seconds(BEETHOVEN[1]) - 202.0).abs() / 202.0 < 0.02,
            "{}",
            seconds(BEETHOVEN[1])
        );
        assert!(
            (seconds(BEETHOVEN[2]) - 163.0).abs() / 163.0 < 0.02,
            "{}",
            seconds(BEETHOVEN[2])
        );
        assert!(
            (seconds(BEETHOVEN[0]) - 613.0).abs() / 613.0 < 0.02,
            "{}",
            seconds(BEETHOVEN[0])
        );
        let e = estimate(&BEETHOVEN, false, &speeds(c), Basis::Typical);
        assert!((e.read_seconds - 978.0).abs() / 978.0 < 0.01, "{e:?}");
        assert_eq!(e.sectors, 217_307);
    }

    #[test]
    fn the_rate_per_mm_is_recovered_from_a_timed_read() {
        let c = rate_per_mm_from(&BEETHOVEN, 2, 978.0);
        assert!((c - 12.0).abs() < 0.1, "{c}");
        // and a single track, as measured: track 2 took 202 s for two passes
        let c2 = rate_per_mm_from(&BEETHOVEN[1..2], 2, 202.0);
        assert!((c2 - 11.92).abs() < 0.2, "{c2}");
    }

    #[test]
    fn the_same_number_of_sectors_takes_less_time_further_out_on_the_disc() {
        let inner = pass_seconds(0, 100_000, 12.0);
        let outer = pass_seconds(200_000, 300_000, 12.0);
        assert!(outer < inner * 0.7, "{inner} vs {outer}");
    }

    #[test]
    fn a_longer_disc_takes_longer_but_not_in_proportion_to_its_sectors() {
        let short = estimate(&[(0, 100_000)], false, &speeds(12.0), Basis::Typical);
        let long = estimate(&[(0, 300_000)], false, &speeds(12.0), Basis::Typical);
        assert!(long.total_seconds > short.total_seconds);
        assert!(long.total_seconds < short.total_seconds * 3.0 * 0.85);
    }

    #[test]
    fn the_estimate_adds_encoding_and_a_scan_per_track() {
        let e = estimate(&BEETHOVEN, true, &speeds(12.0), Basis::Typical);
        let expected_encode = 217_307.0 * SECTOR_BYTES / 10.0e6;
        assert!((e.encode_seconds - expected_encode).abs() < 1e-9);
        assert_eq!(e.scan_seconds, 6.0, "2 s for each of three tracks");
        let plain = estimate(&BEETHOVEN, false, &speeds(12.0), Basis::Typical);
        assert_eq!(plain.scan_seconds, 0.0);
        assert!((e.total_seconds - plain.total_seconds - 6.0).abs() < 1e-9);
    }

    #[test]
    fn a_faster_drive_takes_proportionally_less_time_to_read() {
        let slow = estimate(&BEETHOVEN, false, &speeds(10.0), Basis::Typical);
        let fast = estimate(&BEETHOVEN, false, &speeds(20.0), Basis::Typical);
        assert!((slow.read_seconds / fast.read_seconds - 2.0).abs() < 1e-9);
    }

    #[test]
    fn an_empty_or_backwards_range_costs_nothing() {
        assert_eq!(pass_seconds(100, 100, 12.0), 0.0);
        assert_eq!(pass_seconds(200, 100, 12.0), 0.0);
        let e = estimate(&[], true, &speeds(12.0), Basis::Typical);
        assert_eq!(e.total_seconds, 0.0);
    }

    #[test]
    fn the_basis_is_said_in_words() {
        assert_eq!(
            Basis::History { samples: 3 }.words(),
            "based on this drive's last 3 rips"
        );
        assert_eq!(
            Basis::History { samples: 1 }.words(),
            "based on this drive's last 1 rip"
        );
        assert!(Basis::Typical.words().contains("typical speed"));
    }

    #[test]
    fn only_audio_tracks_count_towards_the_work() {
        use drive_discovery::parse_toc;
        let tracks = [(1u8, 0u8, 0u32), (2, 0, 3000), (3, 4, 9000)];
        let len = 2 + 8 * (tracks.len() + 1);
        let mut out = vec![(len >> 8) as u8, len as u8, 1, 3];
        for (number, control, lba) in tracks {
            out.extend([0, 0x10 | control, number, 0]);
            out.extend(lba.to_be_bytes());
        }
        out.extend([0, 0x10, 0xAA, 0]);
        out.extend(12_000u32.to_be_bytes());
        let toc = parse_toc(&out).unwrap();
        assert_eq!(
            audio_ranges(&toc),
            [(0, 3000), (3000, 9000)],
            "the data track is not counted"
        );
    }

    #[test]
    fn speeds_as_cd_multiples() {
        assert!((speed_x(600.0) - 8.0).abs() < 1e-9);
        assert!((speed_x(75.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_typical_figures_are_below_what_was_measured_so_unknown_drives_finish_early() {
        assert!(typical().read_rate_per_mm < 12.0);
    }

    #[test]
    fn with_no_history_the_typical_figures_are_used_and_said_so() {
        let (t, basis) = throughput_from(&[]);
        assert_eq!(t, typical());
        assert_eq!(basis, Basis::Typical);
    }

    #[test]
    fn history_uses_the_median_of_its_samples() {
        let samples = [sample(10.0), sample(14.0), sample(12.0)];
        let (t, basis) = throughput_from(&samples);
        assert_eq!(t.read_rate_per_mm, 12.0);
        assert_eq!(basis, Basis::History { samples: 3 });
        let (t, _) = throughput_from(&[sample(10.0), sample(14.0)]);
        assert_eq!(t.read_rate_per_mm, 12.0, "median of two is their mean");
    }

    #[test]
    fn a_missing_scan_time_falls_back_to_the_typical_one() {
        let s = Sample {
            scan_seconds_per_track: None,
            ..sample(12.0)
        };
        let (t, _) = throughput_from(&[s]);
        assert_eq!(t.scan_seconds_per_track, typical().scan_seconds_per_track);
    }

    #[test]
    fn absurd_samples_are_not_believed() {
        for bad in [
            sample(0.0),
            sample(-5.0),
            sample(f64::NAN),
            sample(f64::INFINITY),
            sample(0.01),
            sample(1.0e6),
            Sample {
                encode_bytes_per_sec: 0.0,
                ..sample(12.0)
            },
            Sample {
                scan_seconds_per_track: Some(-1.0),
                ..sample(12.0)
            },
        ] {
            assert!(!bad.is_sane(), "{bad:?}");
        }
        assert!(sample(12.0).is_sane());
    }

    #[test]
    fn a_sample_is_recorded_and_read_back_per_drive() {
        let (h, dir) = history();
        let a = drive_key("hp HLDS", "DVDROM DUD1N", "MDM2");
        let b = drive_key("ACME", "CD 9000", "1.0");
        assert!(h.record(&a, sample(12.0)).unwrap());
        assert!(h.record(&a, sample(13.0)).unwrap());
        assert!(h.record(&b, sample(20.0)).unwrap());
        let (ta, basis_a) = h.throughput(&a).unwrap();
        assert_eq!(basis_a, Basis::History { samples: 2 });
        assert_eq!(ta.read_rate_per_mm, 12.5);
        let (tb, basis_b) = h.throughput(&b).unwrap();
        assert_eq!(basis_b, Basis::History { samples: 1 });
        assert_eq!(tb.read_rate_per_mm, 20.0);
        let (_, other) = h.throughput("someone else").unwrap();
        assert_eq!(other, Basis::Typical, "drives do not share history");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_last_few_samples_are_kept() {
        let (h, dir) = history();
        let k = drive_key("a", "b", "c");
        for i in 0..8 {
            h.record(&k, sample(10.0 + f64::from(i))).unwrap();
        }
        let (t, basis) = h.throughput(&k).unwrap();
        assert_eq!(
            basis,
            Basis::History {
                samples: HISTORY_SAMPLES
            }
        );
        // the last five are 13..17; their median is 15
        assert_eq!(t.read_rate_per_mm, 15.0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unbelievable_sample_is_refused_and_writes_nothing() {
        let (h, dir) = history();
        assert!(!h.record("k", sample(0.0)).unwrap());
        assert!(!dir.exists());
    }

    #[test]
    fn the_file_holds_only_numbers_and_the_drive_name() {
        let (h, dir) = history();
        let key = drive_key("hp HLDS", "DVDROM DUD1N", "MDM2");
        h.record(&key, sample(12.0)).unwrap();
        let text = fs::read_to_string(&h.path).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let drives = v["drives"].as_object().unwrap();
        assert_eq!(drives.keys().collect::<Vec<_>>(), [&key]);
        let first = &drives[&key][0];
        let mut fields: Vec<&String> = first.as_object().unwrap().keys().collect();
        fields.sort();
        assert_eq!(
            fields,
            [
                "encode_bytes_per_sec",
                "read_rate_per_mm",
                "scan_seconds_per_track"
            ]
        );
        assert!(first.as_object().unwrap().values().all(|x| x.is_number()));
        let leftovers = fs::read_dir(h.path.parent().unwrap()).unwrap().count();
        assert_eq!(leftovers, 1, "no temporary file is left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_is_an_error_and_is_left_alone() {
        for (i, text) in [
            "not json",
            "[]",
            r#"{"drives": 5}"#,
            r#"{"drives": {"k": 5}}"#,
            r#"{"drives": {"k": [5]}}"#,
            r#"{"drives": {"k": [{"read_rate_per_mm": 12}]}}"#,
            r#"{"drives": {"k": [{"read_rate_per_mm": 0, "encode_bytes_per_sec": 1e7}]}}"#,
            r#"{"drives": {}, "title": "x"}"#,
            r#"{"drives": {"k": [{"read_rate_per_mm": 12, "encode_bytes_per_sec": 1e7, "title": "x"}]}}"#,
        ]
        .iter()
        .enumerate()
        {
            let (h, dir) = history();
            fs::create_dir_all(h.path.parent().unwrap()).unwrap();
            fs::write(&h.path, text).unwrap();
            assert!(h.throughput("k").is_err(), "case {i}: {text}");
            assert!(
                h.record("k", sample(12.0)).is_err(),
                "case {i} was overwritten"
            );
            assert_eq!(fs::read_to_string(&h.path).unwrap(), *text);
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_drive_key_ignores_spacing_but_not_firmware() {
        assert_eq!(
            drive_key("hp  HLDS", " DVDROM DUD1N", "MDM2 "),
            drive_key("hp HLDS", "DVDROM DUD1N", "MDM2")
        );
        assert_ne!(
            drive_key("hp HLDS", "DVDROM DUD1N", "MDM2"),
            drive_key("hp HLDS", "DVDROM DUD1N", "MDM3")
        );
    }
}
