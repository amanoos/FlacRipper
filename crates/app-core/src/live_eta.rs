//! The remaining time of a rip that is running, kept honest as the real speed becomes known.
//!
//! It is fed the engine's own events (which track and pass, how many sectors, when encoding
//! starts and ends) together with a clock reading in seconds, so a test can replay a whole rip
//! without waiting. Work is counted in the same units the estimate uses (radius travelled over
//! the disc, both passes), so a stretch near the outer edge, which reads faster, weighs right.
//! Early on the figure is the pre-rip estimate; as reading progresses it hands over to what was
//! observed, so a slow stretch (re-reads) raises the remaining time as it should.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::estimate::{
    radius_mm, rate_per_mm_from, speed_x, Estimate, Sample, Throughput, AREA_PER_SECTOR_MM2,
    SECTOR_BYTES,
};
use crate::events::{Event, EventSink};

/// How much of the work must be done before the observed speed is trusted fully.
const TRUST_AFTER: f64 = 0.10;
/// The speed is called an estimate until this much of the work or this much reading time is done.
const ESTIMATING_WORK: f64 = 0.03;
const ESTIMATING_SECONDS: f64 = 10.0;
/// The recent stretch the observed speed is taken from, in seconds.
const WINDOW_SECONDS: f64 = 30.0;
const MIN_WINDOW_SPAN: f64 = 5.0;
/// After a pass or a track starts, the drive's speed is not used for this long: it has just
/// seeked and reads slowly for a while, and that is not what the rest of the rip will be like.
const SETTLE_SECONDS: f64 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EtaSnapshot {
    pub elapsed_seconds: f64,
    pub remaining_seconds: f64,
    /// Not enough has been read yet for the figure to rest on what was observed.
    pub estimating: bool,
    /// The current read speed as a CD multiple, when there is a recent stretch to take it from.
    pub speed_x: Option<f64>,
    /// How far through, from time spent against time expected; it never goes backwards.
    pub fraction: f64,
}

#[derive(Debug, Clone, Copy)]
struct Range {
    track: u8,
    start: u32,
    end: u32,
}

impl Range {
    fn sectors(&self) -> f64 {
        f64::from(self.end - self.start)
    }
    /// Radius travelled in one pass.
    fn travel(&self) -> f64 {
        radius_mm(f64::from(self.end)) - radius_mm(f64::from(self.start))
    }
}

#[derive(Debug, Clone, Copy)]
enum Phase {
    Idle,
    Reading { since: f64 },
    Encoding { track: u8, since: f64 },
}

pub struct LiveEta {
    ranges: Vec<Range>,
    pre: Estimate,
    speeds: Throughput,
    total_work: f64,
    total_sectors: f64,

    phase: Phase,
    finished_work: f64,
    partial_work: f64,
    read_time_closed: f64,
    window: VecDeque<(f64, f64, f64)>, // (clock, work, sectors read in this track)
    encoded_bytes: f64,
    encode_time: f64,
    scan_started: Option<f64>,
    scan_done: bool,
    scan_elapsed: Option<f64>,
    /// The pass the last progress event was in; the window restarts when it changes.
    last_pass: Option<u8>,
    /// Progress seen before this clock reading is left out of the recent window.
    window_opens_at: f64,
    /// The last rate per mm the recent window gave. The rate per mm does not depend on where on
    /// the disc the head is, so it carries over a pass or track change, while the window is
    /// empty and the whole-run average would count the seek as reading.
    settled_rate: Option<f64>,
    best_fraction: f64,
}

impl LiveEta {
    /// `ranges` are the audio tracks to be ripped as `(track, start, end)` in the order they
    /// are ripped; `pre` is the estimate made before the rip, and `speeds` the figures it used.
    pub fn new(ranges: &[(u8, u32, u32)], scan: bool, pre: Estimate, speeds: Throughput) -> Self {
        let ranges: Vec<Range> = ranges
            .iter()
            .filter(|&&(_, s, e)| e > s)
            .map(|&(track, start, end)| Range { track, start, end })
            .collect();
        let total_work = ranges.iter().map(|r| 2.0 * r.travel()).sum();
        let total_sectors = ranges.iter().map(Range::sectors).sum();
        Self {
            ranges,
            pre,
            speeds,
            total_work,
            total_sectors,
            phase: Phase::Idle,
            finished_work: 0.0,
            partial_work: 0.0,
            read_time_closed: 0.0,
            window: VecDeque::new(),
            encoded_bytes: 0.0,
            encode_time: 0.0,
            scan_started: None,
            scan_done: !scan,
            scan_elapsed: None,
            last_pass: None,
            window_opens_at: 0.0,
            settled_rate: None,
            best_fraction: 0.0,
        }
    }

    fn range_of(&self, track: u8) -> Option<Range> {
        self.ranges.iter().copied().find(|r| r.track == track)
    }

    /// Tell it what happened, at this clock reading (seconds since the run began).
    pub fn on_event(&mut self, now: f64, event: &Event) {
        match event {
            Event::Step { name, state, .. } if name == "subchannel" => match state.as_str() {
                "started" => self.scan_started = Some(now),
                "done" => {
                    self.scan_done = true;
                    self.scan_elapsed = self.scan_started.map(|t| (now - t).max(0.0));
                }
                "skipped" | "failed" => self.scan_done = true,
                _ => {}
            },
            Event::TrackStart { .. } => {
                self.phase = Phase::Reading { since: now };
                self.partial_work = 0.0;
                self.last_pass = None;
                self.window.clear();
                self.window_opens_at = now + SETTLE_SECONDS;
            }
            Event::Pass {
                track,
                pass,
                done,
                total,
            } => {
                let Some(r) = self.range_of(*track) else {
                    return;
                };
                if *total == 0 {
                    return;
                }
                // Going back to the start of the track for the second pass costs a seek, and the
                // drive reads slowly for a moment after it. A speed taken over a stretch that
                // includes it is not the drive's speed, so the recent window starts again.
                if self.last_pass.is_some_and(|p| p != *pass) {
                    self.window.clear();
                    self.window_opens_at = now + SETTLE_SECONDS;
                }
                self.last_pass = Some(*pass);
                let n = r.sectors();
                let in_pass = f64::from((*done).min(*total)) / f64::from(*total) * n;
                let second_pass = f64::from(pass.saturating_sub(1).min(1));
                let this_pass =
                    radius_mm(f64::from(r.start) + in_pass) - radius_mm(f64::from(r.start));
                self.partial_work = second_pass * r.travel() + this_pass;
                let sectors = second_pass * n + in_pass;
                let work = self.finished_work + self.partial_work;
                if now >= self.window_opens_at {
                    self.window.push_back((now, work, sectors));
                }
                if let Some(rate) = self.window_rate() {
                    self.settled_rate = Some(rate);
                }
                while self
                    .window
                    .front()
                    .is_some_and(|&(t, _, _)| now - t > WINDOW_SECONDS)
                {
                    self.window.pop_front();
                }
            }
            Event::Encoding { track } => {
                if let Phase::Reading { since } = self.phase {
                    self.read_time_closed += (now - since).max(0.0);
                }
                if let Some(r) = self.range_of(*track) {
                    self.finished_work += 2.0 * r.travel();
                }
                self.partial_work = 0.0;
                self.window.clear();
                self.phase = Phase::Encoding {
                    track: *track,
                    since: now,
                };
            }
            Event::TrackDone { track, .. } => {
                if let Phase::Encoding { since, .. } = self.phase {
                    if let Some(r) = self.range_of(*track) {
                        self.encoded_bytes += r.sectors() * SECTOR_BYTES;
                        self.encode_time += (now - since).max(0.0);
                    }
                }
                self.phase = Phase::Idle;
            }
            _ => {}
        }
    }

    fn work_now(&self) -> f64 {
        self.finished_work + self.partial_work
    }

    fn read_time_now(&self, now: f64) -> f64 {
        match self.phase {
            Phase::Reading { since } => self.read_time_closed + (now - since).max(0.0),
            _ => self.read_time_closed,
        }
    }

    /// The rate per mm seen over the recent stretch, or over the whole read so far.
    /// The rate per mm over the recent window, if it spans enough time.
    fn window_rate(&self) -> Option<f64> {
        let k = AREA_PER_SECTOR_MM2;
        if let (Some(&(t0, w0, _)), Some(&(t1, w1, _))) = (self.window.front(), self.window.back())
        {
            if t1 - t0 >= MIN_WINDOW_SPAN && w1 > w0 {
                return Some(2.0 * (w1 - w0) / (k * (t1 - t0)));
            }
        }
        None
    }

    fn observed_rate(&self, now: f64) -> Option<f64> {
        let k = AREA_PER_SECTOR_MM2;
        if let Some(r) = self.window_rate().or(self.settled_rate) {
            return Some(r);
        }
        let read = self.read_time_now(now);
        let work = self.work_now();
        (read > 0.0 && work > 0.0).then(|| 2.0 * work / (k * read))
    }

    fn remaining_encode(&self, now: f64) -> f64 {
        let bps = if self.encode_time > 0.0 && self.encoded_bytes > 0.0 {
            self.encoded_bytes / self.encode_time
        } else {
            self.speeds.encode_bytes_per_sec
        };
        let mut bytes = (self.total_sectors * SECTOR_BYTES - self.encoded_bytes).max(0.0);
        if let Phase::Encoding { track, since } = self.phase {
            if let Some(r) = self.range_of(track) {
                // The track being encoded counts only for what is left of it.
                let spent = ((now - since).max(0.0) * bps).min(r.sectors() * SECTOR_BYTES);
                bytes = (bytes - spent).max(0.0);
            }
        }
        bytes / bps
    }

    fn remaining_scan(&self, now: f64) -> f64 {
        if self.scan_done {
            return 0.0;
        }
        let spent = self.scan_started.map_or(0.0, |t| (now - t).max(0.0));
        (self.pre.scan_seconds - spent).max(0.0)
    }

    /// What this rip measured, once every track has been read and encoded.
    pub fn measured(&self) -> Option<Measured> {
        let all_bytes = self.total_sectors * SECTOR_BYTES;
        if self.ranges.is_empty() || (self.encoded_bytes - all_bytes).abs() > 1.0 {
            return None;
        }
        Some(Measured {
            ranges: self.ranges.iter().map(|r| (r.start, r.end)).collect(),
            read_seconds: self.read_time_closed,
            encoded_bytes: self.encoded_bytes,
            encode_seconds: self.encode_time,
            scan_seconds: self.scan_elapsed,
        })
    }

    pub fn snapshot(&mut self, now: f64) -> EtaSnapshot {
        let k = AREA_PER_SECTOR_MM2;
        let work = self.work_now();
        let trust = if self.total_work > 0.0 {
            (work / (TRUST_AFTER * self.total_work)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let rate = match self.observed_rate(now) {
            Some(observed) => self.speeds.read_rate_per_mm * (1.0 - trust) + observed * trust,
            None => self.speeds.read_rate_per_mm,
        };
        let remaining_work = (self.total_work - work).max(0.0);
        let remaining_read = 2.0 * remaining_work / (k * rate);
        let remaining = remaining_read + self.remaining_encode(now) + self.remaining_scan(now);

        let elapsed = now.max(0.0);
        let raw_fraction = if elapsed + remaining > 0.0 {
            elapsed / (elapsed + remaining)
        } else {
            1.0
        };
        self.best_fraction = self.best_fraction.max(raw_fraction.clamp(0.0, 1.0));

        let read_time = self.read_time_now(now);
        let estimating = work < ESTIMATING_WORK * self.total_work || read_time < ESTIMATING_SECONDS;
        let speed = match (self.window.front(), self.window.back()) {
            (Some(&(t0, _, s0)), Some(&(t1, _, s1))) if t1 - t0 >= 3.0 && s1 > s0 => {
                Some(speed_x((s1 - s0) / (t1 - t0)))
            }
            _ => None,
        };
        EtaSnapshot {
            elapsed_seconds: elapsed,
            remaining_seconds: remaining.max(0.0),
            estimating,
            speed_x: speed,
            fraction: self.best_fraction,
        }
    }
}

/// The speeds one finished rip showed.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// The audio sector ranges that were read (twice each).
    pub ranges: Vec<(u32, u32)>,
    pub read_seconds: f64,
    pub encoded_bytes: f64,
    pub encode_seconds: f64,
    pub scan_seconds: Option<f64>,
}

impl Measured {
    /// The history sample this rip gives, if its figures are believable.
    pub fn to_sample(&self) -> Option<Sample> {
        if self.read_seconds <= 0.0 || self.encode_seconds <= 0.0 {
            return None;
        }
        let sample = Sample {
            read_rate_per_mm: rate_per_mm_from(&self.ranges, 2, self.read_seconds),
            encode_bytes_per_sec: self.encoded_bytes / self.encode_seconds,
            scan_seconds_per_track: self
                .scan_seconds
                .map(|s| s / self.ranges.len().max(1) as f64),
        };
        sample.is_sane().then_some(sample)
    }
}

/// A clock reading in seconds since the run began.
pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

/// Feeds a `LiveEta` from the events of a running rip and adds an `Eta` event, at most once per
/// whole second, to what goes on to the window.
pub struct EtaTracker {
    eta: Mutex<LiveEta>,
    clock: Clock,
    last_second: Mutex<i64>,
}

impl EtaTracker {
    pub fn new(eta: LiveEta, clock: Clock) -> Arc<Self> {
        Arc::new(Self {
            eta: Mutex::new(eta),
            clock,
            last_second: Mutex::new(-1),
        })
    }

    /// The sink to give the rip: it passes every event on to `inner` and follows each with a
    /// fresh `Eta` when a new second has begun.
    pub fn sink(self: &Arc<Self>, inner: EventSink) -> EventSink {
        let me = self.clone();
        Arc::new(move |event: &Event| {
            inner(event);
            let now = (me.clock)();
            let Ok(mut eta) = me.eta.lock() else {
                return;
            };
            eta.on_event(now, event);
            let second = now.floor() as i64;
            let Ok(mut last) = me.last_second.lock() else {
                return;
            };
            if second <= *last {
                return;
            }
            *last = second;
            let snapshot = eta.snapshot(now);
            drop(eta);
            drop(last);
            inner(&Event::Eta {
                elapsed: snapshot.elapsed_seconds.round() as u32,
                remaining: snapshot.remaining_seconds.round() as u32,
                estimating: snapshot.estimating,
                speed_tenths: snapshot.speed_x.map(|x| (x * 10.0).round() as u32),
                permille: (snapshot.fraction * 1000.0).round() as u32,
            });
        })
    }

    /// Seconds since the run began.
    pub fn elapsed(&self) -> f64 {
        (self.clock)().max(0.0)
    }

    pub fn measured(&self) -> Option<Measured> {
        self.eta.lock().ok().and_then(|e| e.measured())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::estimate::{estimate, Basis};

    const DISC: [(u8, u32, u32); 3] = [
        (1, 33, 119_773),
        (2, 119_773, 171_105),
        (3, 171_105, 217_340),
    ];

    fn speeds(rate: f64) -> Throughput {
        Throughput {
            read_rate_per_mm: rate,
            encode_bytes_per_sec: 10.0e6,
            scan_seconds_per_track: 2.0,
        }
    }

    fn ranges() -> Vec<(u32, u32)> {
        DISC.iter().map(|&(_, s, e)| (s, e)).collect()
    }

    fn live(pre_rate: f64, scan: bool) -> LiveEta {
        let t = speeds(pre_rate);
        LiveEta::new(
            &DISC,
            scan,
            estimate(&ranges(), scan, &t, Basis::Typical),
            t,
        )
    }

    fn step(state: &str) -> Event {
        Event::Step {
            name: "subchannel".into(),
            state: state.into(),
            detail: String::new(),
        }
    }

    /// A scripted rip: events with their clock readings, for a drive whose real rate per mm
    /// is `c`, slowed by a factor between two clock readings if `slow` is given.
    fn script(c: f64, scan: bool, slow: Option<(f64, f64, f64)>) -> (Vec<(f64, Event)>, f64) {
        script_with_seek(c, scan, slow, 0.0)
    }

    /// Like `script`, with `seek` seconds lost when the drive goes back to the start of the
    /// track for its second pass (a real drive does, and reads slowly for a moment after).
    fn script_with_seek(
        c: f64,
        scan: bool,
        slow: Option<(f64, f64, f64)>,
        seek: f64,
    ) -> (Vec<(f64, Event)>, f64) {
        let mut ev = Vec::new();
        let mut t = 0.0;
        if scan {
            ev.push((t, step("started")));
            t += 6.0;
            ev.push((t, step("done")));
        }
        for &(track, s, e) in &DISC {
            let n = e - s;
            ev.push((
                t,
                Event::TrackStart {
                    track,
                    first_lba: s,
                    last_lba: e - 1,
                    sectors: n,
                },
            ));
            for pass in 1..=2u8 {
                if pass == 2 {
                    t += seek;
                }
                // After a seek the drive reads slowly for a while (measured: about 30 s at
                // 70 to 85% of its speed). A scripted seek brings that with it.
                let pass_started = t;
                let mut lba = f64::from(s);
                while lba < f64::from(e) {
                    let settling = seek > 0.0 && pass == 2 && t - pass_started < 20.0;
                    let factor = match slow {
                        Some((from, to, f)) if t >= from && t < to => f,
                        _ if settling => 0.75,
                        _ => 1.0,
                    };
                    // One second of reading advances this many sectors; the last chunk of a pass
                    // is partial and takes proportionally less time, as it does on a real drive.
                    let step = c * radius_mm(lba) * factor;
                    let left = f64::from(e) - lba;
                    if step > left {
                        t += left / step;
                        lba = f64::from(e);
                    } else {
                        t += 1.0;
                        lba += step;
                    }
                    ev.push((
                        t,
                        Event::Pass {
                            track,
                            pass,
                            done: (lba - f64::from(s)).min(f64::from(n)) as u32,
                            total: n,
                        },
                    ));
                }
            }
            ev.push((t, Event::Encoding { track }));
            t += f64::from(n) * SECTOR_BYTES / 10.0e6;
            ev.push((
                t,
                Event::TrackDone {
                    track,
                    status: "secure".into(),
                },
            ));
        }
        (ev, t)
    }

    #[test]
    fn before_anything_happens_the_estimate_stands_and_says_estimating() {
        let mut l = live(12.0, true);
        let s = l.snapshot(0.0);
        let pre = estimate(&ranges(), true, &speeds(12.0), Basis::Typical);
        assert!(
            (s.remaining_seconds - pre.total_seconds).abs() < 1.0,
            "{s:?}"
        );
        assert!(s.estimating);
        assert_eq!(s.speed_x, None);
        assert_eq!(s.fraction, 0.0);
    }

    #[test]
    fn with_a_right_estimate_the_remaining_time_runs_down_to_zero_at_the_end() {
        let (events, end) = script(12.0, false, None);
        let mut l = live(12.0, false);
        let mut last = f64::MAX;
        for (t, e) in &events {
            l.on_event(*t, e);
            let s = l.snapshot(*t);
            // it never rises when everything goes as expected (a little rounding is allowed)
            assert!(s.remaining_seconds <= last + 2.0, "{t}: {s:?} after {last}");
            last = s.remaining_seconds;
        }
        let s = l.snapshot(end);
        assert!(s.remaining_seconds < 2.0, "{s:?}");
        assert!(s.fraction > 0.97, "{s:?}");
    }

    #[test]
    fn halfway_through_the_figure_matches_what_is_really_left() {
        let (events, end) = script(12.0, false, None);
        let mut l = live(12.0, false);
        let half = end / 2.0;
        let mut checked = false;
        for (t, e) in &events {
            l.on_event(*t, e);
            if !checked && *t >= half {
                let s = l.snapshot(*t);
                let real = end - *t;
                assert!(
                    (s.remaining_seconds - real).abs() / real < 0.05,
                    "estimated {} against {real}",
                    s.remaining_seconds
                );
                checked = true;
            }
        }
        assert!(checked);
    }

    #[test]
    fn the_seek_back_to_the_start_for_the_second_pass_does_not_throw_the_figure_off() {
        // A real drive loses a few seconds going back to the inner edge for pass 2 and then
        // reads slowly for about twenty seconds. (Measured on the DUD1N: the figure was 17 to 20%
        // too high for about 40 s after the pass change until the settling was ignored.) The
        // speed over that stretch is not the drive's speed.
        let (events, end) = script_with_seek(12.0, false, None, 6.0);
        let mut l = live(12.0, false);
        let mut worst: f64 = 0.0;
        let mut at = 0.0;
        for (t, e) in &events {
            l.on_event(*t, e);
            if *t > 100.0 {
                let s = l.snapshot(*t);
                let real = end - *t;
                if real > 60.0 {
                    // The last pass's own seek (6 s here) and slow settling (about 5 s lost) are
                    // not knowable beforehand, so the tolerance is 10% of what is left or 12 s,
                    // whichever is larger.
                    let allowed = (0.10 * real).max(12.0);
                    let off = (s.remaining_seconds - real).abs() / allowed;
                    if off > worst {
                        worst = off;
                        at = *t;
                    }
                }
            }
        }
        assert!(
            worst < 1.0,
            "outside the tolerance at {at} s ({worst:.2} times it)"
        );
    }

    #[test]
    fn a_long_seek_at_the_pass_change_does_not_inflate_the_figure_while_nothing_is_read() {
        // The page asks for the figure every second, also while the drive is seeking and no
        // progress comes in. Measured on the DUD1N (runs 2 and 3): 17 to 20% too high for about
        // 40 s after the pass change, because the whole-run average counted the seek as reading.
        let seek = 60.0;
        let (events, _) = script_with_seek(12.0, false, None, seek);
        let mut l = live(12.0, false);
        let mut i = 0;
        // Up to the end of pass 1 of the first track.
        let mut t_change = 0.0;
        while let Some((t, e)) = events.get(i) {
            if matches!(e, Event::Pass { pass: 2, .. }) {
                break;
            }
            l.on_event(*t, e);
            t_change = *t;
            i += 1;
        }
        let before = l.snapshot(t_change).remaining_seconds;
        let mut worst: f64 = 0.0;
        for dt in 1..=(seek as u32 + 40) {
            let now = t_change + f64::from(dt);
            while let Some((t, e)) = events.get(i) {
                if *t > now {
                    break;
                }
                l.on_event(*t, e);
                i += 1;
            }
            let shown = l.snapshot(now).remaining_seconds;
            // Counting down from `before`, plus the seek (which is lost time) and a little.
            let jump = shown - (before - f64::from(dt));
            worst = worst.max(jump - (seek + 10.0 + 0.03 * before));
        }
        assert!(
            worst <= 0.0,
            "the figure was {worst:.0} s above the allowance"
        );
    }

    #[test]
    fn a_pessimistic_start_converges_on_the_truth_as_reading_goes_on() {
        // The estimate assumed a drive of 9 per mm; the real one is 12.
        let (events, end) = script(12.0, false, None);
        let mut l = live(9.0, false);
        let mut early = None;
        let mut later = None;
        for (t, e) in &events {
            l.on_event(*t, e);
            if early.is_none() && *t > 20.0 {
                early = Some((*t, l.snapshot(*t)));
            }
            if later.is_none() && *t > end * 0.4 {
                later = Some((*t, l.snapshot(*t)));
            }
        }
        let (te, se) = early.unwrap();
        let (tl, sl) = later.unwrap();
        let err = |t: f64, s: &EtaSnapshot| (s.remaining_seconds - (end - t)).abs() / (end - t);
        assert!(err(tl, &sl) < 0.06, "later error {}", err(tl, &sl));
        assert!(
            err(tl, &sl) < err(te, &se),
            "it should get better, not worse"
        );
    }

    #[test]
    fn a_slow_stretch_raises_the_remaining_time() {
        let (fast, _) = script(12.0, false, None);
        // Half speed from 100 s to 400 s.
        let (slow, _) = script(12.0, false, Some((100.0, 400.0, 0.5)));
        let at = |events: &[(f64, Event)], when: f64| {
            let mut l = live(12.0, false);
            let mut snap = None;
            for (t, e) in events {
                l.on_event(*t, e);
                if snap.is_none() && *t >= when {
                    snap = Some(l.snapshot(*t));
                }
            }
            snap.unwrap()
        };
        let a = at(&fast, 300.0);
        let b = at(&slow, 300.0);
        // At the same moment the slow run has done less and is going slower.
        assert!(
            b.remaining_seconds > a.remaining_seconds * 1.15,
            "{a:?} {b:?}"
        );
        assert!(b.speed_x.unwrap() < a.speed_x.unwrap(), "{a:?} {b:?}");
    }

    #[test]
    fn the_speed_shown_is_the_real_recent_speed() {
        let (events, _) = script(12.0, false, None);
        let mut l = live(12.0, false);
        let mut checked = false;
        for (t, e) in &events {
            l.on_event(*t, e);
            if !checked && *t > 300.0 {
                if let Event::Pass { track, done, .. } = e {
                    let s = l.snapshot(*t);
                    // where on the disc the reading is right now
                    let lba = f64::from(DISC[usize::from(*track) - 1].1) + f64::from(*done);
                    let expected = 12.0 * radius_mm(lba) / 75.0;
                    let got = s.speed_x.expect("a speed in the middle of reading");
                    assert!(
                        (got - expected).abs() / expected < 0.2,
                        "{got} against about {expected}"
                    );
                    checked = true;
                }
            }
        }
        assert!(checked);
    }

    #[test]
    fn the_scan_counts_until_it_is_done() {
        let mut l = live(12.0, true);
        l.on_event(0.0, &step("started"));
        let during = l.snapshot(2.0).remaining_seconds;
        l.on_event(6.0, &step("done"));
        let after = l.snapshot(6.0).remaining_seconds;
        assert!(
            during - after > 3.0,
            "the scan's time should have left the total: {during} {after}"
        );
        let mut none = live(12.0, false);
        assert!(
            none.snapshot(0.0).remaining_seconds < live(12.0, true).snapshot(0.0).remaining_seconds
        );
    }

    #[test]
    fn the_fraction_never_goes_backwards_and_stays_in_range() {
        let (events, _) = script(12.0, true, Some((200.0, 500.0, 0.3)));
        let mut l = live(12.0, true);
        let mut last = 0.0;
        for (t, e) in &events {
            l.on_event(*t, e);
            let s = l.snapshot(*t);
            assert!(s.fraction >= last, "{t}: {} after {last}", s.fraction);
            assert!((0.0..=1.0).contains(&s.fraction));
            assert!(s.remaining_seconds >= 0.0);
            last = s.fraction;
        }
    }

    #[test]
    fn it_stops_saying_estimating_once_enough_has_been_read() {
        let (events, _) = script(12.0, false, None);
        let mut l = live(12.0, false);
        let mut early = None;
        let mut late = None;
        for (t, e) in &events {
            l.on_event(*t, e);
            if early.is_none() && *t >= 3.0 {
                early = Some(l.snapshot(*t));
            }
            if late.is_none() && *t >= 120.0 {
                late = Some(l.snapshot(*t));
            }
        }
        assert!(early.unwrap().estimating);
        assert!(!late.unwrap().estimating);
    }

    #[test]
    fn odd_input_does_not_panic_or_go_negative() {
        let mut l = LiveEta::new(
            &[],
            false,
            estimate(&[], false, &speeds(12.0), Basis::Typical),
            speeds(12.0),
        );
        l.on_event(
            1.0,
            &Event::Pass {
                track: 9,
                pass: 1,
                done: 5,
                total: 0,
            },
        );
        l.on_event(2.0, &Event::Encoding { track: 4 });
        l.on_event(
            3.0,
            &Event::TrackDone {
                track: 4,
                status: "secure".into(),
            },
        );
        let s = l.snapshot(5.0);
        assert!(s.remaining_seconds >= 0.0 && s.remaining_seconds.is_finite());
        assert!((0.0..=1.0).contains(&s.fraction));
        // a clock that runs backwards is tolerated
        let s = l.snapshot(-1.0);
        assert!(s.elapsed_seconds >= 0.0);
        // events for a track that is not in the plan are ignored
        let mut other = live(12.0, false);
        let before = other.snapshot(1.0).remaining_seconds;
        other.on_event(
            1.0,
            &Event::Pass {
                track: 77,
                pass: 1,
                done: 5,
                total: 10,
            },
        );
        assert_eq!(other.snapshot(1.0).remaining_seconds, before);
    }

    // ---- the tracker and what a finished rip measured ----

    fn clock_at(t: &Arc<Mutex<f64>>) -> Clock {
        let t = t.clone();
        Arc::new(move || *t.lock().unwrap())
    }

    #[test]
    fn the_tracker_passes_every_event_on_and_adds_an_eta_once_a_second() {
        let time = Arc::new(Mutex::new(0.0));
        let tracker = EtaTracker::new(live(12.0, false), clock_at(&time));
        let (sink, seen) = crate::events::collecting_sink();
        let wrapped = tracker.sink(sink);
        let pass = |done| Event::Pass {
            track: 1,
            pass: 1,
            done,
            total: 119_740,
        };
        *time.lock().unwrap() = 0.2;
        wrapped(&Event::TrackStart {
            track: 1,
            first_lba: 33,
            last_lba: 119_772,
            sectors: 119_740,
        });
        for (i, t) in [0.4, 0.7, 1.1, 1.5, 1.9, 2.3].iter().enumerate() {
            *time.lock().unwrap() = *t;
            wrapped(&pass(100 * (i as u32 + 1)));
        }
        let got = seen.lock().unwrap();
        let passes = got
            .iter()
            .filter(|e| matches!(e, Event::Pass { .. }))
            .count();
        let etas = got
            .iter()
            .filter(|e| matches!(e, Event::Eta { .. }))
            .count();
        assert_eq!(passes, 6, "every event is passed on");
        assert_eq!(etas, 3, "one for each second that began: 0, 1 and 2");
    }

    #[test]
    fn an_eta_event_carries_whole_numbers_that_make_sense() {
        let time = Arc::new(Mutex::new(0.0));
        let tracker = EtaTracker::new(live(12.0, false), clock_at(&time));
        let (sink, seen) = crate::events::collecting_sink();
        let wrapped = tracker.sink(sink);
        *time.lock().unwrap() = 5.0;
        wrapped(&Event::Note("hello".into()));
        let got = seen.lock().unwrap();
        let Some(Event::Eta {
            elapsed,
            remaining,
            estimating,
            permille,
            ..
        }) = got.iter().find(|e| matches!(e, Event::Eta { .. })).cloned()
        else {
            panic!("no eta event: {got:?}");
        };
        assert_eq!(elapsed, 5);
        assert!(remaining > 900 && remaining < 1100, "{remaining}");
        assert!(estimating);
        assert!(permille <= 1000);
        assert!((tracker.elapsed() - 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_finished_rip_yields_a_sample_close_to_the_drive_it_ran_on() {
        let (events, _) = script(12.0, true, None);
        let time = Arc::new(Mutex::new(0.0));
        let tracker = EtaTracker::new(live(10.0, true), clock_at(&time));
        let (sink, _) = crate::events::collecting_sink();
        let wrapped = tracker.sink(sink);
        for (t, e) in &events {
            *time.lock().unwrap() = *t;
            wrapped(e);
        }
        let m = tracker
            .measured()
            .expect("every track was read and encoded");
        let sample = m.to_sample().expect("believable figures");
        assert!((sample.read_rate_per_mm - 12.0).abs() < 0.3, "{sample:?}");
        assert!(
            (sample.encode_bytes_per_sec - 10.0e6).abs() / 10.0e6 < 0.02,
            "{sample:?}"
        );
        let per_track = sample.scan_seconds_per_track.unwrap();
        assert!(
            (per_track - 2.0).abs() < 0.01,
            "6 s for three tracks: {per_track}"
        );
    }

    #[test]
    fn nothing_is_measured_until_every_track_is_done() {
        let (events, _) = script(12.0, false, None);
        let mut l = live(12.0, false);
        assert!(l.measured().is_none());
        // stop before the last track's encoding finishes
        let cut = events
            .iter()
            .position(|(_, e)| matches!(e, Event::TrackDone { track: 3, .. }))
            .unwrap();
        for (t, e) in &events[..cut] {
            l.on_event(*t, e);
        }
        assert!(l.measured().is_none(), "a cancelled rip must not count");
        let (t, e) = &events[cut];
        l.on_event(*t, e);
        assert!(l.measured().is_some());
    }

    #[test]
    fn absurd_measurements_make_no_sample() {
        let zero = Measured {
            ranges: vec![(0, 1000)],
            read_seconds: 0.0,
            encoded_bytes: 2.0e6,
            encode_seconds: 1.0,
            scan_seconds: None,
        };
        assert!(zero.to_sample().is_none());
        let stalled = Measured {
            read_seconds: 1.0e9,
            ..zero.clone()
        };
        assert!(stalled.to_sample().is_none(), "a rate far below any drive");
    }
}
