//! What a rip did, measured while it ran: for each track how long reading took, how long making
//! and checking the FLAC file took, how many sectors were read again, and (once the files exist)
//! how big the FLAC file is next to the audio it holds. The window shows these as the activity
//! report after a rip. Nothing here changes what a rip does: it listens to the events the rip
//! already sends and reads the size of the files afterwards.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::events::{Event, EventSink};
use crate::live_eta::Clock;

/// Bytes of audio in one CD sector (588 stereo 16-bit frames).
const SECTOR_BYTES: u64 = 2352;
/// Sectors per second of audio.
const SECTORS_PER_SECOND: f64 = 75.0;

/// What was observed for one track that finished.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackTiming {
    pub number: u8,
    pub sectors: u32,
    /// From the track being started to the encoder taking over: reading, both passes and re-reads.
    pub read_seconds: f64,
    /// From the encoder taking over to the track being done: making the FLAC file and decoding it
    /// again to check it.
    pub encode_seconds: f64,
    /// Sectors that were read again because they did not match.
    pub retries: u32,
}

#[derive(Debug)]
struct Entry {
    number: u8,
    sectors: u32,
    started: f64,
    encoding_at: Option<f64>,
    done_at: Option<f64>,
    retries: u32,
}

/// Records the timing of each track from the events of a rip.
pub struct Activity {
    clock: Clock,
    entries: Mutex<Vec<Entry>>,
}

impl Activity {
    pub fn new(clock: Clock) -> Arc<Self> {
        Arc::new(Self {
            clock,
            entries: Mutex::new(Vec::new()),
        })
    }

    /// The sink to give the rip: it notes what it needs from each event and passes every event on.
    pub fn sink(self: &Arc<Self>, inner: EventSink) -> EventSink {
        let me = self.clone();
        Arc::new(move |event: &Event| {
            me.note(event);
            inner(event);
        })
    }

    fn note(&self, event: &Event) {
        let now = (self.clock)();
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        match event {
            Event::TrackStart { track, sectors, .. } => entries.push(Entry {
                number: *track,
                sectors: *sectors,
                started: now,
                encoding_at: None,
                done_at: None,
                retries: 0,
            }),
            Event::Retry { track, .. } => {
                if let Some(e) = entries.iter_mut().rev().find(|e| e.number == *track) {
                    e.retries += 1;
                }
            }
            Event::Encoding { track } => {
                if let Some(e) = entries.iter_mut().rev().find(|e| e.number == *track) {
                    e.encoding_at = Some(now);
                }
            }
            Event::TrackDone { track, .. } => {
                if let Some(e) = entries.iter_mut().rev().find(|e| e.number == *track) {
                    e.done_at = Some(now);
                }
            }
            _ => {}
        }
    }

    /// The tracks that were finished, in the order they were ripped. A track that was cancelled
    /// part way has no finish and is left out; one that never reached the encoder (so nothing
    /// was encoded) counts all its time as reading.
    pub fn timings(&self) -> Vec<TrackTiming> {
        let Ok(entries) = self.entries.lock() else {
            return Vec::new();
        };
        entries
            .iter()
            .filter_map(|e| {
                let done = e.done_at?;
                let split = e.encoding_at.unwrap_or(done);
                Some(TrackTiming {
                    number: e.number,
                    sectors: e.sectors,
                    read_seconds: (split - e.started).max(0.0),
                    encode_seconds: (done - split).max(0.0),
                    retries: e.retries,
                })
            })
            .collect()
    }
}

/// One whole number per mille: `part` of `whole`, rounded, or none for an empty whole.
fn permille(part: u64, whole: u64) -> Option<u64> {
    (whole > 0).then(|| ((part as f64 / whole as f64) * 1000.0).round() as u64)
}

/// A read speed in tenths of a CD multiple (82 is 8.2x): seconds of audio per second of reading.
fn speed_tenths(audio_seconds: f64, read_seconds: f64) -> Option<u64> {
    (read_seconds > 0.0).then(|| ((audio_seconds / read_seconds) * 10.0).round() as u64)
}

/// The activity report as the window receives it. `files` are each ripped track's number and the
/// name of its FLAC file in `dir`; a size that cannot be read is left out, not guessed.
pub fn report_json(timings: &[TrackTiming], dir: Option<&Path>, files: &[(u8, String)]) -> Value {
    let mut tracks = Vec::new();
    let (mut audio, mut read, mut encode) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut pcm_total, mut flac_total, mut sized_pcm) = (0u64, 0u64, 0u64);
    let mut retries = 0u32;
    for t in timings {
        let audio_seconds = f64::from(t.sectors) / SECTORS_PER_SECOND;
        let pcm_bytes = u64::from(t.sectors) * SECTOR_BYTES;
        let flac_bytes = dir
            .zip(files.iter().find(|(n, _)| *n == t.number))
            .and_then(|(dir, (_, name))| {
                name.ends_with(".flac")
                    .then(|| std::fs::metadata(dir.join(name)).ok())
                    .flatten()
                    .map(|m| m.len())
            });
        audio += audio_seconds;
        read += t.read_seconds;
        encode += t.encode_seconds;
        pcm_total += pcm_bytes;
        retries += t.retries;
        if let Some(b) = flac_bytes {
            flac_total += b;
            sized_pcm += pcm_bytes;
        }
        tracks.push(json!({
            "number": t.number,
            "audio_seconds": audio_seconds,
            "read_seconds": t.read_seconds,
            "encode_seconds": t.encode_seconds,
            "total_seconds": t.read_seconds + t.encode_seconds,
            "retries": t.retries,
            "speed_tenths": speed_tenths(audio_seconds, t.read_seconds),
            "pcm_bytes": pcm_bytes,
            "flac_bytes": flac_bytes,
            "ratio_permille": flac_bytes.and_then(|b| permille(b, pcm_bytes)),
        }));
    }
    json!({
        "tracks": tracks,
        "total": {
            "audio_seconds": audio,
            "read_seconds": read,
            "encode_seconds": encode,
            "total_seconds": read + encode,
            "retries": retries,
            "speed_tenths": speed_tenths(audio, read),
            "pcm_bytes": pcm_total,
            // Only the tracks whose file could be measured, against their own audio.
            "flac_bytes": (sized_pcm > 0).then_some(flac_total),
            "ratio_permille": permille(flac_total, sized_pcm),
        },
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn clock(times: Vec<f64>) -> (Clock, Arc<Mutex<usize>>) {
        let at = Arc::new(Mutex::new(0usize));
        let seen = at.clone();
        let clock: Clock = Arc::new(move || {
            let mut i = seen.lock().unwrap();
            let t = times[(*i).min(times.len() - 1)];
            *i += 1;
            t
        });
        (clock, at)
    }

    fn feed(activity: &Arc<Activity>, events: &[Event]) {
        let sink = activity.sink(Arc::new(|_| {}));
        for e in events {
            sink(e);
        }
    }

    fn start(track: u8, sectors: u32) -> Event {
        Event::TrackStart {
            track,
            first_lba: 0,
            last_lba: sectors - 1,
            sectors,
        }
    }

    fn done(track: u8) -> Event {
        Event::TrackDone {
            track,
            status: "secure".into(),
        }
    }

    #[test]
    fn each_track_gets_its_reading_and_encoding_time_and_its_re_reads() {
        // start 0, retry 5, retry 6, encoding 40, done 50; then a second track.
        let (clock, _) = clock(vec![0.0, 5.0, 6.0, 40.0, 50.0, 50.0, 80.0, 90.0]);
        let a = Activity::new(clock);
        feed(
            &a,
            &[
                start(1, 7500),
                Event::Retry { track: 1, lba: 10 },
                Event::Retry { track: 1, lba: 11 },
                Event::Encoding { track: 1 },
                done(1),
                start(2, 3000),
                Event::Encoding { track: 2 },
                done(2),
            ],
        );
        let t = a.timings();
        assert_eq!(t.len(), 2);
        assert_eq!(
            t[0],
            TrackTiming {
                number: 1,
                sectors: 7500,
                read_seconds: 40.0,
                encode_seconds: 10.0,
                retries: 2
            }
        );
        assert_eq!(
            (t[1].number, t[1].read_seconds, t[1].encode_seconds),
            (2, 30.0, 10.0)
        );
    }

    #[test]
    fn a_track_that_was_cancelled_part_way_is_left_out() {
        let (clock, _) = clock(vec![0.0, 1.0, 2.0]);
        let a = Activity::new(clock);
        feed(
            &a,
            &[
                start(1, 750),
                Event::Encoding { track: 1 },
                done(1),
                start(2, 750),
            ],
        );
        assert_eq!(a.timings().len(), 1);
    }

    #[test]
    fn every_event_still_reaches_the_window() {
        let (clock, _) = clock(vec![0.0]);
        let a = Activity::new(clock);
        let seen = Arc::new(Mutex::new(0));
        let counter = seen.clone();
        let sink = a.sink(Arc::new(move |_| *counter.lock().unwrap() += 1));
        sink(&Event::Note("x".into()));
        sink(&start(1, 10));
        assert_eq!(*seen.lock().unwrap(), 2);
    }

    #[test]
    fn the_report_has_speeds_and_the_size_of_each_flac_next_to_its_audio() {
        let dir = std::env::temp_dir().join(format!("flacripper-activity-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 7500 sectors = 100 s of audio = 17,640,000 bytes; the file is 8,820,000 (half).
        fs::write(dir.join("01.flac"), vec![0u8; 8_820_000]).unwrap();
        let timings = [TrackTiming {
            number: 1,
            sectors: 7500,
            read_seconds: 20.0,
            encode_seconds: 5.0,
            retries: 1,
        }];
        let r = report_json(&timings, Some(&dir), &[(1, "01.flac".into())]);
        let t = &r["tracks"][0];
        assert_eq!(t["audio_seconds"], 100.0);
        assert_eq!(t["speed_tenths"], 50, "100 s of audio in 20 s is 5.0x");
        assert_eq!(t["total_seconds"], 25.0);
        assert_eq!(t["pcm_bytes"], 17_640_000u64);
        assert_eq!(t["flac_bytes"], 8_820_000u64);
        assert_eq!(t["ratio_permille"], 500);
        assert_eq!(t["retries"], 1);
        assert_eq!(r["total"]["ratio_permille"], 500);
        assert_eq!(r["total"]["speed_tenths"], 50);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cannot_be_measured_gives_no_size_and_no_ratio() {
        let timings = [TrackTiming {
            number: 1,
            sectors: 750,
            read_seconds: 0.0,
            encode_seconds: 0.0,
            retries: 0,
        }];
        // No folder, a partial file name, and zero reading time: nothing is guessed.
        for (dir, files) in [
            (None, vec![(1u8, "01.flac".to_string())]),
            (
                Some(Path::new("Z:\\nowhere")),
                vec![(1, "01.flac".to_string())],
            ),
            (
                Some(Path::new("Z:\\nowhere")),
                vec![(1, "track01.pcm.partial".to_string())],
            ),
        ] {
            let r = report_json(&timings, dir, &files);
            let t = &r["tracks"][0];
            assert!(t["flac_bytes"].is_null(), "{t}");
            assert!(t["ratio_permille"].is_null(), "{t}");
            assert!(t["speed_tenths"].is_null(), "no reading time, no speed");
        }
        assert!(report_json(&timings, None, &[])["total"]["flac_bytes"].is_null());
    }
}
