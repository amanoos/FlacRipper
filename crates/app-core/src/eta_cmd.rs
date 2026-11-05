//! `discovery eta`: how long ripping the disc in the drive would take. It reads only the table of
//! contents (and the history of earlier rips, if there is one), starts nothing and writes
//! nothing. The figure is for a clean disc and says so.

use drive_discovery::{probe_toc, read_inquiry};
use mmc_transport::{CancelToken, SptiTransport};

use crate::estimate::{self, drive_key, estimate, Basis, Estimate, History};
use crate::read_test::Failure;

/// An exact time in words: "42 s", "16 min 17 s", "1 h 2 min 5 s".
pub fn exact(seconds: f64) -> String {
    let s = if seconds.is_finite() && seconds > 0.0 {
        seconds.round() as u64
    } else {
        0
    };
    let (h, m, rest) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h} h {m} min {rest} s")
    } else if m > 0 {
        format!("{m} min {rest} s")
    } else {
        format!("{rest} s")
    }
}

/// A time ahead, rounded so it never sounds exact: "about 40 s", "about 17 min", "about 1 h 30 min".
pub fn about(seconds: f64) -> String {
    let s = if seconds.is_finite() && seconds > 0.0 {
        seconds
    } else {
        0.0
    };
    if s < 60.0 {
        let r = (s / 5.0).round() as u64 * 5;
        return if r >= 60 {
            "about 1 min".to_string()
        } else {
            format!("about {r} s")
        };
    }
    if s < 5400.0 {
        return format!("about {} min", (s / 60.0).round() as u64);
    }
    let minutes = (s / 300.0).round() as u64 * 5;
    let (h, m) = (minutes / 60, minutes % 60);
    if m == 0 {
        format!("about {h} h")
    } else {
        format!("about {h} h {m} min")
    }
}

/// The text `discovery eta` prints.
pub fn render(e: &Estimate, tracks: usize, scan: bool, note: Option<&str>) -> String {
    let mut text = format!(
        "Expect {} for a clean disc ({}).\n",
        about(e.total_seconds),
        e.basis.words()
    );
    text.push_str(&format!(
        "  audio to rip:            {} sectors on {tracks} track{}\n",
        e.sectors,
        if tracks == 1 { "" } else { "s" }
    ));
    text.push_str(&format!(
        "  reading, both passes:    {}\n",
        exact(e.read_seconds)
    ));
    text.push_str(&format!(
        "  encoding and FLAC check: {}\n",
        exact(e.encode_seconds)
    ));
    text.push_str(&if scan {
        format!("  sub-channel scan:        {}\n", exact(e.scan_seconds))
    } else {
        "  sub-channel scan:        not included\n".to_string()
    });
    text.push_str(&format!(
        "  total:                   {}\n",
        exact(e.total_seconds)
    ));
    if let Some(n) = note {
        text.push_str(&format!("Note: {n}\n"));
    }
    text.push_str(
        "This is an estimate, not a promise. A scratched disc takes longer, because sectors that \
         do not read cleanly are read again, and how many cannot be known before the rip. Nothing \
         was read from the disc beyond its table of contents.\n",
    );
    text
}

/// Estimate the rip of the disc in the drive. Reads the table of contents only.
pub fn run_eta(drive: char, scan: bool) -> Result<String, Failure> {
    let transport = SptiTransport::open(drive).map_err(|e| Failure::Device(e.to_string()))?;
    let cancel = CancelToken::new();
    let info = probe_toc(&transport, &cancel);
    let toc = info.toc.value.ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            info.toc.source
        ))
    })?;
    let ranges = estimate::audio_ranges(&toc);
    if ranges.is_empty() {
        return Err(Failure::Usage("the disc has no audio track to rip".into()));
    }
    let key = read_inquiry(&transport, &cancel)
        .ok()
        .map(|i| drive_key(&i.vendor, &i.product, &i.revision));
    let (speeds, basis, note) = match key.as_deref().map(|k| History::standard().throughput(k)) {
        Some(Ok((t, b))) => (t, b, None),
        Some(Err(e)) => (
            estimate::typical(),
            Basis::Typical,
            Some(format!(
                "the history of earlier rips could not be used ({e})"
            )),
        ),
        None => (estimate::typical(), Basis::Typical, None),
    };
    let e = estimate(&ranges, scan, &speeds, basis);
    Ok(render(&e, ranges.len(), scan, note.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::estimate::{typical, Throughput};

    const BEETHOVEN: [(u32, u32); 3] = [(33, 119_773), (119_773, 171_105), (171_105, 217_340)];

    fn speeds() -> Throughput {
        Throughput {
            read_rate_per_mm: 12.0,
            encode_bytes_per_sec: 10.0e6,
            scan_seconds_per_track: 2.0,
        }
    }

    #[test]
    fn exact_times_read_like_the_window_writes_them() {
        assert_eq!(exact(0.0), "0 s");
        assert_eq!(exact(42.0), "42 s");
        assert_eq!(exact(60.0), "1 min 0 s");
        assert_eq!(exact(702.0), "11 min 42 s");
        assert_eq!(exact(3725.0), "1 h 2 min 5 s");
        assert_eq!(exact(-5.0), "0 s");
        assert_eq!(exact(f64::NAN), "0 s");
    }

    #[test]
    fn about_times_never_sound_exact() {
        assert_eq!(about(42.0), "about 40 s");
        assert_eq!(about(5.0), "about 5 s");
        assert_eq!(about(130.0), "about 2 min");
        assert_eq!(about(1043.0), "about 17 min");
        assert_eq!(about(75.0), "about 1 min");
        assert_eq!(about(5400.0), "about 1 h 30 min");
        assert_eq!(about(8000.0), "about 2 h 15 min");
        assert_eq!(about(f64::NAN), "about 0 s");
    }

    #[test]
    fn the_text_gives_the_figure_its_parts_its_basis_and_the_caveat() {
        let e = estimate(&BEETHOVEN, true, &speeds(), Basis::History { samples: 3 });
        let t = render(&e, 3, true, None);
        assert!(
            t.starts_with(
                "Expect about 17 min for a clean disc (based on this drive's last 3 rips)."
            ),
            "{t}"
        );
        assert!(t.contains("217307 sectors on 3 tracks"), "{t}");
        assert!(t.contains("reading, both passes:"), "{t}");
        assert!(t.contains("sub-channel scan:        6 s"), "{t}");
        assert!(t.contains("not a promise"), "{t}");
        assert!(t.contains("scratched disc takes longer"), "{t}");
        assert!(t.contains("table of contents"), "{t}");
    }

    #[test]
    fn without_the_scan_it_says_so_and_the_total_drops() {
        let with = estimate(&BEETHOVEN, true, &speeds(), Basis::Typical);
        let without = estimate(&BEETHOVEN, false, &speeds(), Basis::Typical);
        let t = render(&without, 3, false, None);
        assert!(t.contains("sub-channel scan:        not included"), "{t}");
        assert!(without.total_seconds < with.total_seconds);
    }

    #[test]
    fn with_no_history_it_says_typical_speed() {
        let e = estimate(&BEETHOVEN, false, &typical(), Basis::Typical);
        assert!(render(&e, 3, false, None).contains("typical speed; this drive has no history yet"));
    }

    #[test]
    fn a_history_problem_is_mentioned_but_does_not_stop_the_estimate() {
        let e = estimate(&BEETHOVEN, false, &typical(), Basis::Typical);
        let t = render(
            &e,
            3,
            false,
            Some("the history of earlier rips could not be used (damaged)"),
        );
        assert!(
            t.contains("Note: the history of earlier rips could not be used (damaged)"),
            "{t}"
        );
        assert!(t.contains("Expect about"));
    }

    #[test]
    fn one_track_is_not_called_tracks() {
        let e = estimate(&[(0, 5000)], false, &speeds(), Basis::Typical);
        assert!(render(&e, 1, false, None).contains("on 1 track\n"));
    }
}
