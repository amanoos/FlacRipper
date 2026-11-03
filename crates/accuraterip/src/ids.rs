use std::fmt;

use drive_discovery::Toc;

/// Why a TOC cannot be turned into AccurateRip disc IDs.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("the disc has no tracks")]
    NoTracks,
    #[error("{0} tracks is more than the 99 a CD can hold")]
    TooManyTracks(usize),
    #[error("the track start addresses are not in ascending order")]
    NotAscending,
    #[error("the lead-out does not come after the last track")]
    LeadoutTooEarly,
    #[error("the drive did not report a lead-out, so the disc ID cannot be computed")]
    NoLeadout,
    #[error("the table of contents is incomplete")]
    IncompleteToc,
    #[error(
        "track {0} is a data track that comes before an audio track; only data tracks after the \
         audio (enhanced CDs) are supported"
    )]
    DataTrack(u8),
    #[error("the first track is number {0}, not 1")]
    FirstTrackNotOne(u8),
}

/// AccurateRip's three disc identifiers, computed from the table of contents alone.
///
/// The rules are those documented by the `cdtoc` crate and used by other rippers: addresses are
/// counted from the start of the disc minus the 150-sector gap (which is our LBA), the lead-out
/// counts as one more track, and `id2` weighs each address by its track position. A data track
/// after the audio (an enhanced CD) is left out of `id1`, `id2` and the track count but is part
/// of the CDDB ID; the published vectors confirm both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscIds {
    pub track_count: u8,
    pub id1: u32,
    pub id2: u32,
    /// The classic CDDB / freedb disc ID.
    pub cddb: u32,
}

impl DiscIds {
    /// An audio-only disc: the start LBA of every track (track 1 first) and the lead-out LBA.
    pub fn from_starts(starts_lba: &[u32], leadout_lba: u32) -> Result<Self, IdError> {
        Self::from_tracks(starts_lba, &[], leadout_lba)
    }

    /// The start LBAs of the audio tracks and of any data tracks that follow them, and the
    /// lead-out LBA of the whole disc.
    pub fn from_tracks(
        audio_lba: &[u32],
        data_lba: &[u32],
        leadout_lba: u32,
    ) -> Result<Self, IdError> {
        if audio_lba.is_empty() {
            return Err(IdError::NoTracks);
        }
        let all: Vec<u32> = audio_lba.iter().chain(data_lba).copied().collect();
        if all.len() > 99 {
            return Err(IdError::TooManyTracks(all.len()));
        }
        if all.windows(2).any(|w| w[0] >= w[1]) {
            return Err(IdError::NotAscending);
        }
        if leadout_lba <= *all.last().expect("not empty") {
            return Err(IdError::LeadoutTooEarly);
        }

        // Track positions are 1-based; the lead-out is the position after the last audio track.
        let mut id1 = 0u32;
        let mut id2 = 0u32;
        for (i, &lba) in audio_lba.iter().chain([&leadout_lba]).enumerate() {
            id1 = id1.wrapping_add(lba);
            id2 = id2.wrapping_add(lba.max(1).wrapping_mul(i as u32 + 1));
        }

        // CDDB: digit sums of every track's start second (150-sector gap included), plus the
        // length in seconds from the first track to the lead-out.
        let second = |lba: u32| (u64::from(lba) + 150) / 75;
        let digit_sum = |mut n: u64| {
            let mut sum = 0;
            while n > 0 {
                sum += n % 10;
                n /= 10;
            }
            sum
        };
        let n: u64 = all.iter().map(|&l| digit_sum(second(l))).sum();
        let total = second(leadout_lba) - second(all[0]);
        let cddb = (((n % 255) << 24) | (total << 8)) as u32 | all.len() as u32;

        Ok(DiscIds {
            track_count: audio_lba.len() as u8,
            id1,
            id2,
            cddb,
        })
    }

    /// From a table of contents. Data tracks are accepted only after the audio tracks.
    pub fn from_toc(toc: &Toc) -> Result<Self, IdError> {
        if !toc.complete {
            return Err(IdError::IncompleteToc);
        }
        if let Some(first) = toc.tracks.first() {
            if first.number != 1 {
                return Err(IdError::FirstTrackNotOne(first.number));
            }
        }
        let leadout = toc.leadout_lba.ok_or(IdError::NoLeadout)?;
        let mut audio = Vec::new();
        let mut data = Vec::new();
        for t in &toc.tracks {
            if t.is_audio {
                if let Some(d) = toc
                    .tracks
                    .iter()
                    .find(|d| !d.is_audio && d.number < t.number)
                {
                    return Err(IdError::DataTrack(d.number));
                }
                audio.push(t.lba_start);
            } else {
                data.push(t.lba_start);
            }
        }
        Self::from_tracks(&audio, &data, leadout)
    }

    /// `dBAR-<tracks>-<id1>-<id2>-<cddb>.bin`, the name of this disc's database file.
    pub fn file_name(&self) -> String {
        format!("dBAR-{self}.bin")
    }

    /// The file name under the three directories named by the last three hex digits of `id1`,
    /// last digit first. The database server's base address is not part of this crate.
    pub fn relative_path(&self) -> String {
        let id1 = format!("{:08x}", self.id1);
        let digits: Vec<char> = id1.chars().rev().take(3).collect();
        format!(
            "{}/{}/{}/{}",
            digits[0],
            digits[1],
            digits[2],
            self.file_name()
        )
    }
}

/// `<tracks:03>-<id1:08x>-<id2:08x>-<cddb:08x>`
impl fmt::Display for DiscIds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:03}-{:08x}-{:08x}-{:08x}",
            self.track_count, self.id1, self.id2, self.cddb
        )
    }
}
