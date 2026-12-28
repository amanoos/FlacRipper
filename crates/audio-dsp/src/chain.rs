//! The whole signal path of a sound profile: input gain, the bands in order, output gain.

use crate::biquad::{Band, Biquad, Coefficients};
use crate::db_to_gain;

/// Keeps its state between blocks, so consecutive tracks can be fed to it as one stream.
#[derive(Debug, Clone)]
pub struct Chain {
    input_gain: f64,
    /// Left and right of each band.
    bands: Vec<[Biquad; 2]>,
    output_gain: f64,
}

impl Chain {
    pub fn new(sample_rate: f64, input_gain_db: f64, bands: &[Band], output_gain_db: f64) -> Chain {
        Chain {
            input_gain: db_to_gain(input_gain_db),
            bands: bands
                .iter()
                .map(|band| {
                    let section = Biquad::new(Coefficients::new(band, sample_rate));
                    [section.clone(), section]
                })
                .collect(),
            output_gain: db_to_gain(output_gain_db),
        }
    }

    /// Process whole stereo frames in place: left, right, left, right...
    pub fn process(&mut self, samples: &mut [f32]) {
        debug_assert!(samples.len().is_multiple_of(2));
        gain(samples, self.input_gain);
        for [left, right] in &mut self.bands {
            for [l, r] in samples.as_chunks_mut::<2>().0 {
                *l = left.next(*l);
                *r = right.next(*r);
            }
        }
        gain(samples, self.output_gain);
    }

    /// Forget the audio so far, for audio that does not continue from it.
    pub fn reset(&mut self) {
        for section in self.bands.iter_mut().flatten() {
            section.reset();
        }
    }
}

fn gain(samples: &mut [f32], factor: f64) {
    if factor != 1.0 {
        for sample in samples {
            *sample = (f64::from(*sample) * factor) as f32;
        }
    }
}
