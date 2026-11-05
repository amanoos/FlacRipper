//! What a job reports while it runs. The engine emits `Event`s to a sink; the command line turns
//! them into the lines it has always printed, and the desktop application turns them into
//! messages for its window. Nothing here decides a status: events are progress and notices only.

use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A track is about to be read: its sectors, first to last.
    TrackStart {
        track: u8,
        first_lba: u32,
        last_lba: u32,
        sectors: u32,
    },
    /// Pass 1 or 2 has handled `done` of `total` sectors.
    Pass {
        track: u8,
        pass: u8,
        done: u32,
        total: u32,
    },
    /// A questionable sector is being read again.
    Retry { track: u8, lba: u32 },
    /// The track is being made into a FLAC file and decoded again to check it.
    Encoding { track: u8 },
    /// A step of a whole-disc run changed state: `started`, `done`, `skipped`, `needs_choice` or
    /// `failed`, with the step's own words.
    Step {
        name: String,
        state: String,
        detail: String,
    },
    /// A track finished with this status (the rip log's word for it).
    TrackDone { track: u8, status: String },
    /// How long the rip has taken and is expected to take still, about once a second. Whole
    /// seconds, tenths of a CD speed multiple and thousandths, so the event stays comparable.
    Eta {
        elapsed: u32,
        remaining: u32,
        /// Not enough has been read yet for the figure to rest on what was observed.
        estimating: bool,
        /// The current read speed in tenths of a CD multiple (82 means 8.2x), when known.
        speed_tenths: Option<u32>,
        /// How far through, in thousandths.
        permille: u32,
    },
    /// Anything else worth telling the person (a request about to be sent, a step skipped).
    Note(String),
}

/// Where events go. Shared between threads, so a window can listen while a job runs.
pub type EventSink = Arc<dyn Fn(&Event) + Send + Sync>;

/// A sink that drops every event.
pub fn discard_sink() -> EventSink {
    Arc::new(|_| {})
}

/// The command line's wording of events: the same lines, at the same 10% steps, as before the
/// events existed.
#[derive(Debug)]
pub struct TextFormatter {
    next_percent: [u32; 2],
    last_retry: Option<u32>,
}

impl Default for TextFormatter {
    fn default() -> Self {
        Self::new()
    }
}

impl TextFormatter {
    pub fn new() -> Self {
        Self {
            next_percent: [10, 10],
            last_retry: None,
        }
    }

    /// The line for an event, if it has one at this moment.
    pub fn format(&mut self, event: &Event) -> Option<String> {
        match event {
            Event::TrackStart {
                track,
                first_lba,
                last_lba,
                sectors,
            } => {
                self.next_percent = [10, 10];
                self.last_retry = None;
                Some(format!(
                    "Ripping track {track} (LBA {first_lba}..{last_lba}, {sectors} sectors); each \
                     sector is read at least twice..."
                ))
            }
            Event::Pass {
                pass, done, total, ..
            } => {
                let percent = (u64::from(*done) * 100 / u64::from((*total).max(1))) as u32;
                let next = &mut self.next_percent[usize::from(*pass).clamp(1, 2) - 1];
                if percent >= *next {
                    *next = percent / 10 * 10 + 10;
                    Some(format!("  pass {pass}: {percent}%"))
                } else {
                    None
                }
            }
            Event::Retry { lba, .. } => {
                if self.last_retry == Some(*lba) {
                    None
                } else {
                    self.last_retry = Some(*lba);
                    Some(format!("  re-reading LBA {lba}"))
                }
            }
            Event::Encoding { track } => Some(format!(
                "Encoding track {track} to FLAC and decoding it again to check it..."
            )),
            // The command line reports steps and finished tracks in its own summary.
            Event::Step { .. } | Event::TrackDone { .. } | Event::Eta { .. } => None,
            Event::Note(text) => Some(text.clone()),
        }
    }
}

/// The command line's sink: the formatted lines on standard error.
pub fn text_sink() -> EventSink {
    let formatter = Mutex::new(TextFormatter::new());
    Arc::new(move |event| {
        let line = formatter
            .lock()
            .map(|mut f| f.format(event))
            .unwrap_or(None);
        if let Some(line) = line {
            eprintln!("{line}");
        }
    })
}

/// A sink that keeps every event, for tests.
pub fn collecting_sink() -> (EventSink, Arc<Mutex<Vec<Event>>>) {
    let store = Arc::new(Mutex::new(Vec::new()));
    let kept = store.clone();
    let sink: EventSink = Arc::new(move |event| {
        if let Ok(mut v) = kept.lock() {
            v.push(event.clone());
        }
    });
    (sink, store)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(pass: u8, done: u32, total: u32) -> Event {
        Event::Pass {
            track: 1,
            pass,
            done,
            total,
        }
    }

    #[test]
    fn the_text_is_what_the_command_line_always_printed() {
        let mut f = TextFormatter::new();
        let start = Event::TrackStart {
            track: 2,
            first_lba: 100,
            last_lba: 199,
            sectors: 100,
        };
        assert_eq!(
            f.format(&start).unwrap(),
            "Ripping track 2 (LBA 100..199, 100 sectors); each sector is read at least twice..."
        );
        assert_eq!(
            f.format(&Event::Encoding { track: 2 }).unwrap(),
            "Encoding track 2 to FLAC and decoding it again to check it..."
        );
        assert_eq!(f.format(&Event::Note("hello".into())).unwrap(), "hello");
    }

    #[test]
    fn passes_print_at_ten_percent_steps_per_pass() {
        let mut f = TextFormatter::new();
        let mut lines = Vec::new();
        for done in 0..=100u32 {
            for p in [1, 2] {
                if let Some(l) = f.format(&pass(p, done, 100)) {
                    lines.push(l);
                }
            }
        }
        // Ten steps for each of the two passes, and nothing in between.
        assert_eq!(lines.len(), 20, "{lines:?}");
        assert_eq!(lines[0], "  pass 1: 10%");
        assert_eq!(lines[1], "  pass 2: 10%");
        assert_eq!(lines[19], "  pass 2: 100%");
    }

    #[test]
    fn a_retry_of_the_same_sector_is_said_once() {
        let mut f = TextFormatter::new();
        let r = |lba| Event::Retry { track: 1, lba };
        assert!(f.format(&r(5)).is_some());
        assert!(f.format(&r(5)).is_none());
        assert!(f.format(&r(6)).is_some());
    }

    #[test]
    fn a_new_track_starts_the_counting_again() {
        let mut f = TextFormatter::new();
        let start = Event::TrackStart {
            track: 1,
            first_lba: 0,
            last_lba: 9,
            sectors: 10,
        };
        f.format(&start);
        assert!(f.format(&pass(1, 10, 10)).is_some());
        assert!(f.format(&pass(1, 10, 10)).is_none());
        f.format(&start);
        assert!(f.format(&pass(1, 10, 10)).is_some());
    }

    #[test]
    fn steps_and_finished_tracks_have_no_line_of_their_own() {
        let mut f = TextFormatter::new();
        let step = Event::Step {
            name: "rip".into(),
            state: "started".into(),
            detail: String::new(),
        };
        assert_eq!(f.format(&step), None);
        let done = Event::TrackDone {
            track: 1,
            status: "secure".into(),
        };
        assert_eq!(f.format(&done), None);
    }

    #[test]
    fn a_zero_total_does_not_divide_by_zero() {
        let mut f = TextFormatter::new();
        let _ = f.format(&pass(1, 0, 0));
    }
}
