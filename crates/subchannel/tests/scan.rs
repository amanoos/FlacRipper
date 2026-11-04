//! The disc scan: pre-gap search and ISRC/MCN gathering, against a model of a disc.

use std::collections::{HashMap, HashSet};

use subchannel::{
    scan_disc, DiscLayout, Found, Limits, Pregap, QData, QError, QFrame, QSource, QTrack,
    ReadError, ScanError, TrackStart,
};

/// A disc the scan can read: track starts, pre-gap lengths, ISRCs and an MCN, with Q frames
/// synthesized for any sector. ADR 3 frames sit at sectors ending in 07 and ADR 2 frames at
/// sectors ending in 57, so every 100 sectors carry one of each.
struct FakeDisc {
    starts: Vec<u32>,
    leadout: u32,
    pregap: HashMap<u8, u32>,
    isrc: HashMap<u8, String>,
    mcn: Option<String>,
    /// Sectors whose Q is unusable (bad CRC).
    bad: HashSet<u32>,
    refuse: bool,
    reads: u32,
    /// Shift of the Q absolute time against the LBA, to model a misaligned drive.
    time_shift: i64,
}

impl FakeDisc {
    fn new(starts: &[u32], leadout: u32) -> Self {
        Self {
            starts: starts.to_vec(),
            leadout,
            pregap: HashMap::new(),
            isrc: HashMap::new(),
            mcn: None,
            bad: HashSet::new(),
            refuse: false,
            reads: 0,
            time_shift: 0,
        }
    }

    fn layout(&self) -> DiscLayout {
        DiscLayout {
            tracks: self
                .starts
                .iter()
                .enumerate()
                .map(|(i, s)| TrackStart {
                    number: (i + 1) as u8,
                    lba: *s,
                })
                .collect(),
            leadout: self.leadout,
        }
    }

    /// The track (1-based) and index that the sector at `lba` belongs to.
    fn place(&self, lba: u32) -> (QTrack, u8) {
        if lba >= self.leadout {
            return (QTrack::LeadOut, 1);
        }
        for n in (1..=self.starts.len()).rev() {
            let start = self.starts[n - 1];
            let gap = self.pregap.get(&(n as u8)).copied().unwrap_or(0);
            let first = if n == 1 { 0 } else { start - gap };
            if lba >= first {
                let index = if lba < start { 0 } else { 1 };
                return (QTrack::Track(n as u8), index);
            }
        }
        (QTrack::LeadIn, 1)
    }

    fn frame(&self, lba: u32) -> Result<QFrame, QError> {
        if self.bad.contains(&lba) {
            return Err(QError::Crc);
        }
        let (track, index) = self.place(lba);
        let absolute = (i64::from(lba) + 150 + self.time_shift) as u32;
        let data = match (lba % 100, track) {
            (7, QTrack::Track(n)) => match self.isrc.get(&n) {
                Some(i) => QData::Isrc(i.clone()),
                None => QData::Position {
                    track,
                    index,
                    relative_frames: 0,
                    absolute_frames: absolute,
                },
            },
            (57, _) if self.mcn.is_some() => QData::Mcn(self.mcn.clone().unwrap()),
            _ => QData::Position {
                track,
                index,
                relative_frames: 0,
                absolute_frames: absolute,
            },
        };
        Ok(QFrame { control: 0, data })
    }
}

impl QSource for FakeDisc {
    fn read_q(&mut self, lba: u32, count: u32) -> Result<Vec<Result<QFrame, QError>>, ReadError> {
        self.reads += 1;
        if self.refuse {
            return Err(ReadError::Refused {
                lba,
                detail: "scripted refusal".to_string(),
            });
        }
        Ok((lba..lba + count).map(|l| self.frame(l)).collect())
    }
}

fn disc() -> FakeDisc {
    FakeDisc::new(&[33, 20_033, 50_033, 80_033], 120_000)
}

fn pregap_of(scan: &subchannel::Scan, track: u8) -> &Pregap {
    &scan
        .tracks
        .iter()
        .find(|t| t.number == track)
        .unwrap()
        .pregap
}

#[test]
fn tracks_without_a_pre_gap_say_so_and_track_one_starts_at_sector_zero() {
    let mut d = disc();
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    // Track 1 starts at 33: the sectors 0..33 are its index 0.
    assert_eq!(pregap_of(&scan, 1), &Pregap::Starts(0));
    for n in 2..=4 {
        assert_eq!(pregap_of(&scan, n), &Pregap::None, "track {n}");
    }
}

#[test]
fn a_pre_gap_is_found_to_the_sector_whatever_its_length() {
    for gap in [1u32, 2, 74, 150, 151, 1234, 9000] {
        let mut d = disc();
        d.pregap.insert(3, gap);
        let layout = d.layout();
        let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
        assert_eq!(
            pregap_of(&scan, 3),
            &Pregap::Starts(50_033 - gap),
            "gap {gap}"
        );
        assert_eq!(pregap_of(&scan, 2), &Pregap::None);
        assert_eq!(pregap_of(&scan, 4), &Pregap::None);
    }
}

#[test]
fn the_search_uses_a_bounded_number_of_reads() {
    let mut d = disc();
    d.pregap.insert(2, 5000);
    d.pregap.insert(4, 150);
    let limits = Limits::default();
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &limits).unwrap();
    assert_eq!(scan.reads, d.reads);
    assert!(
        scan.reads < 4 * (limits.max_reads_per_pregap + 6) + 12,
        "{}",
        scan.reads
    );
}

#[test]
fn a_bad_frame_on_the_boundary_is_read_around_not_guessed() {
    let mut d = disc();
    d.pregap.insert(3, 150);
    d.bad.insert(50_033 - 150); // the very first pre-gap sector
    d.bad.insert(50_033 - 151);
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    // The boundary sector itself cannot be read, so the answer is not given as exact.
    assert!(
        matches!(pregap_of(&scan, 3), Pregap::Unknown(_)),
        "{:?}",
        pregap_of(&scan, 3)
    );
}

#[test]
fn a_dead_stretch_gives_unknown_for_that_track_and_does_not_spoil_the_others() {
    let mut d = disc();
    d.pregap.insert(2, 150);
    d.pregap.insert(4, 150);
    for l in 19_860..19_910 {
        d.bad.insert(l);
    }
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert!(
        matches!(pregap_of(&scan, 2), Pregap::Unknown(_)),
        "{:?}",
        pregap_of(&scan, 2)
    );
    assert_eq!(pregap_of(&scan, 4), &Pregap::Starts(80_033 - 150));
}

#[test]
fn a_q_time_that_disagrees_with_the_sector_read_is_not_used() {
    let mut d = disc();
    d.pregap.insert(3, 150);
    d.time_shift = 2;
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert!(
        matches!(pregap_of(&scan, 3), Pregap::Unknown(reason) if reason.contains("time")),
        "{:?}",
        pregap_of(&scan, 3)
    );
}

fn isrc_of(scan: &subchannel::Scan, track: u8) -> &Found<String> {
    &scan.tracks.iter().find(|t| t.number == track).unwrap().isrc
}

#[test]
fn an_isrc_seen_in_several_frames_is_present_and_a_track_without_one_is_absent() {
    let mut d = disc();
    d.isrc.insert(1, "USRC17607839".to_string());
    d.isrc.insert(2, "GBAYE0601498".to_string());
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    match isrc_of(&scan, 1) {
        Found::Present { value, frames } => {
            assert_eq!(value, "USRC17607839");
            assert!(*frames >= 2, "{frames}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(isrc_of(&scan, 2), Found::Present { value, .. } if value == "GBAYE0601498"));
    assert_eq!(isrc_of(&scan, 3), &Found::Absent);
    assert_eq!(isrc_of(&scan, 4), &Found::Absent);
}

#[test]
fn a_malformed_isrc_is_unreliable_not_used() {
    let mut d = disc();
    d.isrc.insert(1, "US-RC-17-6078".to_string());
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert!(
        matches!(isrc_of(&scan, 1), Found::Unreliable(_)),
        "{:?}",
        isrc_of(&scan, 1)
    );
}

/// A disc whose ADR 3 frames disagree with each other.
struct Conflicting(FakeDisc);

impl QSource for Conflicting {
    fn read_q(&mut self, lba: u32, count: u32) -> Result<Vec<Result<QFrame, QError>>, ReadError> {
        let mut frames = self.0.read_q(lba, count)?;
        for (i, f) in frames.iter_mut().enumerate() {
            if (lba + i as u32) % 200 == 107 {
                if let Ok(frame) = f {
                    if let QData::Isrc(_) = frame.data {
                        frame.data = QData::Isrc("USRC17600000".to_string());
                    }
                }
            }
        }
        Ok(frames)
    }
}

#[test]
fn conflicting_isrc_frames_are_unreliable() {
    let mut inner = disc();
    inner.isrc.insert(1, "USRC17607839".to_string());
    let layout = inner.layout();
    let mut d = Conflicting(inner);
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert!(
        matches!(isrc_of(&scan, 1), Found::Unreliable(_)),
        "{:?}",
        isrc_of(&scan, 1)
    );
}

#[test]
fn the_catalogue_number_is_found_when_valid_and_agreed() {
    let mut d = disc();
    d.mcn = Some("4006381333931".to_string());
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert!(
        matches!(&scan.mcn, Found::Present { value, frames } if value == "4006381333931" && *frames >= 2)
    );
}

#[test]
fn no_catalogue_number_all_zeros_and_a_bad_check_digit() {
    let mut d = disc();
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert_eq!(scan.mcn, Found::Absent);
    let mut d = disc();
    d.mcn = Some("0000000000000".to_string());
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert_eq!(scan.mcn, Found::Absent);
    let mut d = disc();
    d.mcn = Some("4006381333932".to_string());
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert!(matches!(scan.mcn, Found::Unreliable(_)), "{:?}", scan.mcn);
}

#[test]
fn a_one_track_disc_finds_its_catalogue_number() {
    let mut d = FakeDisc::new(&[33], 60_000);
    d.mcn = Some("5901234123457".to_string());
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    assert!(matches!(&scan.mcn, Found::Present { value, .. } if value == "5901234123457"));
}

#[test]
fn a_drive_that_returns_nothing_is_an_error() {
    let mut d = disc();
    d.refuse = true;
    let layout = d.layout_clone();
    assert!(matches!(
        scan_disc(&mut d, &layout, &Limits::default()),
        Err(ScanError::NoData(_))
    ));
}

#[test]
fn a_layout_that_makes_no_sense_is_refused() {
    let mut d = disc();
    let empty = DiscLayout {
        tracks: vec![],
        leadout: 10,
    };
    assert!(matches!(
        scan_disc(&mut d, &empty, &Limits::default()),
        Err(ScanError::Layout(_))
    ));
    let unordered = DiscLayout {
        tracks: vec![
            TrackStart {
                number: 1,
                lba: 500,
            },
            TrackStart {
                number: 2,
                lba: 100,
            },
        ],
        leadout: 1000,
    };
    assert!(matches!(
        scan_disc(&mut d, &unordered, &Limits::default()),
        Err(ScanError::Layout(_))
    ));
}

impl FakeDisc {
    fn layout_clone(&self) -> DiscLayout {
        self.layout()
    }
}

#[test]
fn one_isrc_on_several_tracks_is_not_used_for_any_of_them() {
    // Some pressings carry a single ISRC across the whole disc. An ISRC identifies one
    // recording, so it cannot be a per-track fact when two tracks show the same one.
    let mut d = disc();
    d.isrc.insert(1, "DEF057901270".to_string());
    d.isrc.insert(2, "DEF057901270".to_string());
    d.isrc.insert(3, "DEF057901271".to_string());
    let layout = d.layout();
    let scan = scan_disc(&mut d, &layout, &Limits::default()).unwrap();
    for n in [1, 2] {
        match isrc_of(&scan, n) {
            Found::Unreliable(why) => assert!(why.contains("tracks 1, 2"), "{why}"),
            other => panic!("track {n}: {other:?}"),
        }
    }
    assert!(matches!(isrc_of(&scan, 3), Found::Present { value, .. } if value == "DEF057901271"));
}
