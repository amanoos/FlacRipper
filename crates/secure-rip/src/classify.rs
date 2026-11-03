//! The per-track status, decided from counts alone so the rule is easy to read and test.

/// How the sectors of a track ended up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Sectors expected for the track.
    pub expected: u32,
    /// Verified by the first two reads, no retry needed.
    pub verified_clean: u32,
    /// Verified, but only after extra reads.
    pub verified_after_retries: u32,
    pub inconsistent: u32,
    pub unconfirmed: u32,
    pub unreadable: u32,
}

impl Counts {
    pub fn processed(&self) -> u32 {
        self.verified_clean
            + self.verified_after_retries
            + self.inconsistent
            + self.unconfirmed
            + self.unreadable
    }
}

/// Never "verified" or "accurate": that needs an independent database, which is a later module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackStatus {
    /// Every sector was read at least twice with the cache flushed and the reads matched.
    Secure,
    /// Same, but some sectors needed extra reads.
    SecureAfterRetries,
    /// Some sectors' reads disagree and no value won.
    Uncertain,
    /// Some sectors could not be read or confirmed, or the run did not finish.
    Incomplete,
}

impl TrackStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Secure => "secure",
            Self::SecureAfterRetries => "secure_after_retries",
            Self::Uncertain => "uncertain",
            Self::Incomplete => "incomplete",
        }
    }
}

pub fn classify(counts: &Counts, cancelled: bool) -> TrackStatus {
    if cancelled
        || counts.unreadable > 0
        || counts.unconfirmed > 0
        || counts.processed() < counts.expected
    {
        TrackStatus::Incomplete
    } else if counts.inconsistent > 0 {
        TrackStatus::Uncertain
    } else if counts.verified_after_retries > 0 {
        TrackStatus::SecureAfterRetries
    } else {
        TrackStatus::Secure
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(n: u32) -> Counts {
        Counts {
            expected: n,
            verified_clean: n,
            ..Counts::default()
        }
    }

    #[test]
    fn all_sectors_verified_first_time_is_secure() {
        assert_eq!(classify(&clean(100), false), TrackStatus::Secure);
    }

    #[test]
    fn retries_that_succeeded_are_secure_after_retries() {
        let c = Counts {
            verified_clean: 99,
            verified_after_retries: 1,
            ..clean(100)
        };
        assert_eq!(classify(&c, false), TrackStatus::SecureAfterRetries);
    }

    #[test]
    fn an_inconsistent_sector_makes_the_track_uncertain() {
        let c = Counts {
            verified_clean: 99,
            inconsistent: 1,
            ..clean(100)
        };
        assert_eq!(classify(&c, false), TrackStatus::Uncertain);
    }

    #[test]
    fn unreadable_or_unconfirmed_sectors_make_the_track_incomplete() {
        let unreadable = Counts {
            verified_clean: 99,
            unreadable: 1,
            ..clean(100)
        };
        let unconfirmed = Counts {
            verified_clean: 99,
            unconfirmed: 1,
            ..clean(100)
        };
        assert_eq!(classify(&unreadable, false), TrackStatus::Incomplete);
        assert_eq!(classify(&unconfirmed, false), TrackStatus::Incomplete);
    }

    #[test]
    fn incomplete_outranks_uncertain() {
        let c = Counts {
            verified_clean: 98,
            inconsistent: 1,
            unreadable: 1,
            ..clean(100)
        };
        assert_eq!(classify(&c, false), TrackStatus::Incomplete);
    }

    #[test]
    fn cancelling_or_stopping_short_is_incomplete_even_if_what_was_read_is_clean() {
        assert_eq!(classify(&clean(100), true), TrackStatus::Incomplete);
        let short = Counts {
            expected: 100,
            verified_clean: 60,
            ..Counts::default()
        };
        assert_eq!(classify(&short, false), TrackStatus::Incomplete);
    }

    #[test]
    fn status_names_are_stable() {
        assert_eq!(TrackStatus::Secure.as_str(), "secure");
        assert_eq!(
            TrackStatus::SecureAfterRetries.as_str(),
            "secure_after_retries"
        );
        assert_eq!(TrackStatus::Uncertain.as_str(), "uncertain");
        assert_eq!(TrackStatus::Incomplete.as_str(), "incomplete");
    }
}
