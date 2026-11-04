//! Reading Q frames from a drive and probing what the drive can return, against the scripted
//! fake transport (no hardware).

use mmc_transport::{CancelToken, FakeTransport, Reply, Sense};
use subchannel::{probe, DriveQ, Layout, QData, QSource, QTrack};

fn crc(bytes: &[u8]) -> u16 {
    let mut c: u16 = 0;
    for &b in bytes {
        for bit in (0..8).rev() {
            let top = (c >> 15) & 1;
            let input = u16::from((b >> bit) & 1);
            c <<= 1;
            if top ^ input == 1 {
                c ^= 0x1021;
            }
        }
    }
    !c
}

/// 96 raw bytes holding a position frame for `track`, index 1, at `absolute` frames.
fn raw_position(track: u8, absolute: u32) -> Vec<u8> {
    let bcd = |n: u32| (((n / 10) << 4) | (n % 10)) as u8;
    let (m, s, f) = (absolute / 4500, (absolute / 75) % 60, absolute % 75);
    let mut q = [0u8; 12];
    q[0] = 0x01;
    q[1] = bcd(u32::from(track));
    q[2] = 0x01;
    q[6] = 0;
    q[7] = bcd(m);
    q[8] = bcd(s);
    q[9] = bcd(f);
    let c = crc(&q[..10]);
    q[10] = (c >> 8) as u8;
    q[11] = c as u8;
    (0..96)
        .map(|i| 0xA0 | (((q[i / 8] >> (7 - (i % 8))) & 1) << 6))
        .collect()
}

fn sectors(n: u32, with_user: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..n {
        if with_user {
            out.extend(std::iter::repeat_n(0x55u8, 2352));
        }
        out.extend(raw_position(1, 150 + i));
    }
    out
}

fn illegal_request() -> Sense {
    Sense {
        key: 5,
        asc: 0x24,
        ascq: 0,
        raw: vec![],
    }
}

#[test]
fn a_drive_that_returns_sub_channel_only_gives_checked_frames_for_each_sector() {
    let drive = FakeTransport::new();
    drive.push(Reply::Data(sectors(4, false)));
    let cancel = CancelToken::new();
    let mut source = DriveQ::new(&drive, &cancel, Layout::SubOnly);
    let frames = source.read_q(0, 4).unwrap();
    assert_eq!(frames.len(), 4);
    match &frames[2].as_ref().unwrap().data {
        QData::Position {
            track,
            absolute_frames,
            ..
        } => {
            assert_eq!(*track, QTrack::Track(1));
            assert_eq!(*absolute_frames, 152);
        }
        other => panic!("{other:?}"),
    }
    let cdb = drive.executed_cdbs().remove(0);
    assert_eq!(cdb.as_bytes()[0], 0xBE);
    assert_eq!(cdb.as_bytes()[9], 0x00, "no user data requested");
    assert_eq!(cdb.as_bytes()[10], 0x01, "raw P-W");
}

#[test]
fn with_user_data_the_sub_channel_is_the_tail_of_each_sector() {
    let drive = FakeTransport::new();
    drive.push(Reply::Data(sectors(2, true)));
    let cancel = CancelToken::new();
    let mut source = DriveQ::new(&drive, &cancel, Layout::WithUserData);
    let frames = source.read_q(0, 2).unwrap();
    assert!(frames.iter().all(Result::is_ok));
    assert_eq!(drive.executed_cdbs()[0].as_bytes()[9], 0x10);
}

#[test]
fn a_refused_command_and_a_short_answer_are_errors_not_frames() {
    let cancel = CancelToken::new();
    let drive = FakeTransport::new();
    drive.push(Reply::CheckCondition(illegal_request()));
    let mut source = DriveQ::new(&drive, &cancel, Layout::SubOnly);
    assert!(source.read_q(0, 2).is_err());
    let drive = FakeTransport::new();
    drive.push(Reply::Data(vec![0u8; 96]));
    let mut source = DriveQ::new(&drive, &cancel, Layout::SubOnly);
    assert!(source.read_q(0, 2).is_err());
}

#[test]
fn a_bad_sector_is_reported_for_that_sector_only() {
    let drive = FakeTransport::new();
    let mut data = sectors(3, false);
    data[96 + 10] ^= 0x40; // one Q bit of the middle sector
    drive.push(Reply::Data(data));
    let cancel = CancelToken::new();
    let mut source = DriveQ::new(&drive, &cancel, Layout::SubOnly);
    let frames = source.read_q(0, 3).unwrap();
    assert!(frames[0].is_ok());
    assert!(frames[1].is_err());
    assert!(frames[2].is_ok());
}

#[test]
fn the_probe_reports_each_way_of_asking_separately() {
    let cancel = CancelToken::new();

    // Sub-channel only works; the second way is also tried so both are on record.
    let drive = FakeTransport::new();
    drive.push(Reply::Data(sectors(16, false)));
    drive.push(Reply::Data(sectors(16, true)));
    let report = probe(&drive, &cancel, 100);
    let only = report.sub_only.as_ref().unwrap();
    assert_eq!((only.sectors, only.good, only.bad), (16, 16, 0));
    assert!(matches!(
        only.first.as_ref().unwrap().data,
        QData::Position { .. }
    ));
    assert!(report.with_user_data.is_ok());

    // Only the second way works.
    let drive = FakeTransport::new();
    drive.push(Reply::CheckCondition(illegal_request()));
    drive.push(Reply::Data(sectors(16, true)));
    let report = probe(&drive, &cancel, 100);
    assert!(report.sub_only.is_err());
    assert_eq!(report.with_user_data.as_ref().unwrap().good, 16);

    // A drive that answers with noise: no frame passes its CRC, and the report says so.
    let drive = FakeTransport::new();
    drive.push(Reply::Data(vec![0u8; 96 * 16]));
    drive.push(Reply::Data(vec![0u8; (2352 + 96) * 16]));
    let report = probe(&drive, &cancel, 100);
    let only = report.sub_only.as_ref().unwrap();
    assert_eq!((only.good, only.bad), (0, 16));
    assert!(only.first.is_none());
    assert!(!report.sub_only_usable());
}
