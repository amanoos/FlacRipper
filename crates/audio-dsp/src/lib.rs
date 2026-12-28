//! Audio processing on blocks of interleaved stereo samples: gain, equaliser bands, peak
//! measurement, dither and rounding to whole samples. Pure computation: no files, no threads,
//! no clock, no `unsafe`. The same input and settings always give the same output, however the
//! audio is cut into blocks.

mod biquad;
mod chain;
mod dither;
mod peak;

pub use biquad::{Band, Biquad, Coefficients, FilterKind};
pub use chain::Chain;
pub use dither::{Quantizer, SplitMix64};
pub use peak::peak;

/// Decibels to a factor.
pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// A factor to decibels.
pub fn gain_to_db(gain: f64) -> f64 {
    20.0 * gain.log10()
}
