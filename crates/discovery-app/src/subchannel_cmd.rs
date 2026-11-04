//! `subchannel-probe`: can this drive return the Q sub-channel, and does it pass its CRC? Reads
//! sixteen sectors each way in the first audio track and prints what came back. Read-only; it
//! uses the READ CD command that already reads audio and writes nothing.

use drive_discovery::{probe_toc, Toc};
use mmc_transport::{CancelToken, SptiTransport};
use subchannel::{probe, ProbeReport, ProbeSample, QData, QTrack, PROBE_SECTORS};

use crate::read_test::Failure;

fn timecode(frames: u32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        frames / 4500,
        (frames / 75) % 60,
        frames % 75
    )
}

fn describe_sample(s: &ProbeSample) -> String {
    let mut text = format!(
        "{} of {} Q frames passed their CRC, {} did not",
        s.good, s.sectors, s.bad
    );
    if let Some(frame) = &s.first {
        match &frame.data {
            QData::Position {
                track,
                index,
                absolute_frames,
                ..
            } => {
                let track = match track {
                    QTrack::Track(n) => format!("track {n}"),
                    QTrack::LeadIn => "lead-in".to_string(),
                    QTrack::LeadOut => "lead-out".to_string(),
                };
                text.push_str(&format!(
                    "; the first says {track}, index {index}, absolute time {}",
                    timecode(*absolute_frames)
                ));
            }
            QData::Mcn(m) => {
                text.push_str(&format!("; the first carries the catalogue number {m}"))
            }
            QData::Isrc(i) => text.push_str(&format!("; the first carries the ISRC {i}")),
        }
    }
    text
}

fn describe(way: &str, result: &Result<ProbeSample, String>) -> String {
    match result {
        Ok(s) if s.good > 0 => format!("{way}: usable. {}.\n", describe_sample(s)),
        Ok(s) => format!(
            "{way}: the drive answered but no Q frame passed its CRC. {}.\n",
            describe_sample(s)
        ),
        Err(why) => format!("{way}: not available. {why}.\n"),
    }
}

/// The probe's report as text, including what it does and does not show.
pub fn render_probe(report: &ProbeReport, track: u8) -> String {
    let mut text = format!(
        "Sub-channel probe at LBA {} (in track {track}), {PROBE_SECTORS} sectors each way:\n",
        report.lba
    );
    text.push_str(&describe(
        "Sub-channel only (READ CD, raw P-W, 96 bytes per sector)",
        &report.sub_only,
    ));
    text.push_str(&describe(
        "With the audio bytes (READ CD, 2352 + 96 bytes per sector)",
        &report.with_user_data,
    ));
    text.push_str(
        match (report.sub_only_usable(), report.with_user_data_usable()) {
            (true, _) => "Result: the sub-channel can be read on its own; a scan is possible.\n",
            (false, true) => {
                "Result: the sub-channel can be read only together with the audio bytes; a scan \
                 is possible in that form.\n"
            }
            (false, false) => {
                "Result: no sub-channel data passed its CRC with either request, so this drive \
                 cannot be used for a scan.\n"
            }
        },
    );
    text.push_str(
        "This was observed on this drive and disc just now; it says nothing about other discs or \
         drives, and what the frames carry is what the disc advertises, not checked against any \
         database.\n",
    );
    text
}

/// The first audio track and a sector a little way into it.
pub fn probe_point(toc: &Toc) -> Result<(u8, u32), Failure> {
    let track = toc
        .tracks
        .iter()
        .find(|t| t.is_audio)
        .ok_or_else(|| Failure::Usage("the disc has no audio track".to_string()))?;
    Ok((track.number, track.lba_start + 100))
}

pub fn run_probe(drive: char) -> Result<String, Failure> {
    let transport = SptiTransport::open(drive).map_err(|e| Failure::Device(e.to_string()))?;
    let cancel = CancelToken::new();
    let info = probe_toc(&transport, &cancel);
    let toc = info.toc.value.ok_or_else(|| {
        Failure::Device(format!(
            "cannot read the table of contents: {}",
            info.toc.source
        ))
    })?;
    let (track, lba) = probe_point(&toc)?;
    Ok(render_probe(&probe(&transport, &cancel, lba), track))
}

#[cfg(test)]
mod tests {
    use super::*;
    use subchannel::QFrame;

    fn good(n: usize) -> ProbeSample {
        ProbeSample {
            sectors: 16,
            good: n,
            bad: 16 - n,
            first: (n > 0).then_some(QFrame {
                control: 0,
                data: QData::Position {
                    track: QTrack::Track(1),
                    index: 1,
                    relative_frames: 100,
                    absolute_frames: 4500 + 3 * 75 + 7,
                },
            }),
        }
    }

    #[test]
    fn a_usable_drive_is_described_with_the_first_frame() {
        let text = render_probe(
            &ProbeReport {
                lba: 133,
                sub_only: Ok(good(16)),
                with_user_data: Ok(good(16)),
            },
            1,
        );
        assert!(text.contains("16 of 16 Q frames passed"), "{text}");
        assert!(
            text.contains("track 1, index 1, absolute time 01:03:07"),
            "{text}"
        );
        assert!(text.contains("a scan is possible"), "{text}");
        assert!(text.contains("not checked against any database"), "{text}");
    }

    #[test]
    fn a_drive_that_gives_only_noise_cannot_be_used_and_says_so() {
        let text = render_probe(
            &ProbeReport {
                lba: 133,
                sub_only: Ok(good(0)),
                with_user_data: Err("the drive refused the sub-channel read".to_string()),
            },
            1,
        );
        assert!(text.contains("no Q frame passed its CRC"), "{text}");
        assert!(text.contains("not available"), "{text}");
        assert!(text.contains("cannot be used for a scan"), "{text}");
    }

    #[test]
    fn the_second_way_alone_is_reported_as_such() {
        let text = render_probe(
            &ProbeReport {
                lba: 0,
                sub_only: Err("refused".to_string()),
                with_user_data: Ok(good(15)),
            },
            2,
        );
        assert!(
            text.contains("only together with the audio bytes"),
            "{text}"
        );
    }
}
