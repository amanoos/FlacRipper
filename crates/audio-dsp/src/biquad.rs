//! One equaliser band as a second-order section, with the coefficients of Robert
//! Bristow-Johnson's Audio EQ Cookbook.

use std::f64::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
    /// 0 dB at the centre frequency.
    BandPass,
}

/// What a band does. The caller has checked the values: 0 < `frequency_hz` < half the sample
/// rate, `q` > 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub kind: FilterKind,
    pub frequency_hz: f64,
    /// Used by the peaking and shelf kinds only.
    pub gain_db: f64,
    pub q: f64,
}

/// Normalised so that `a0` is 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coefficients {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coefficients {
    pub fn new(band: &Band, sample_rate: f64) -> Coefficients {
        let w0 = TAU * band.frequency_hz / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * band.q);
        // The cookbook's A: the square root of the gain factor.
        let a = 10f64.powf(band.gain_db / 40.0);
        let shelf = 2.0 * a.sqrt() * alpha;
        let (b0, b1, b2, a0, a1, a2) = match band.kind {
            FilterKind::Peaking => (
                1.0 + alpha * a,
                -2.0 * cos,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos,
                1.0 - alpha / a,
            ),
            FilterKind::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cos + shelf),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - shelf),
                (a + 1.0) + (a - 1.0) * cos + shelf,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - shelf,
            ),
            FilterKind::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cos + shelf),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - shelf),
                (a + 1.0) - (a - 1.0) * cos + shelf,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - shelf,
            ),
            FilterKind::LowPass => (
                (1.0 - cos) / 2.0,
                1.0 - cos,
                (1.0 - cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            FilterKind::HighPass => (
                (1.0 + cos) / 2.0,
                -(1.0 + cos),
                (1.0 + cos) / 2.0,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            FilterKind::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            FilterKind::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        };
        Coefficients {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

/// Below this (-600 dB) the memory of a filter is taken as zero. Otherwise, in digital silence,
/// it shrinks to numbers a processor handles very slowly.
const NOTHING: f64 = 1e-30;

fn settle(z: f64) -> f64 {
    if z.abs() < NOTHING {
        0.0
    } else {
        z
    }
}

/// One second-order section for one channel, transposed direct form II.
#[derive(Debug, Clone)]
pub struct Biquad {
    coefficients: Coefficients,
    z1: f64,
    z2: f64,
}

impl Biquad {
    pub fn new(coefficients: Coefficients) -> Biquad {
        Biquad {
            coefficients,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn next(&mut self, sample: f32) -> f32 {
        let c = &self.coefficients;
        let x = f64::from(sample);
        let y = c.b0 * x + self.z1;
        self.z1 = settle(c.b1 * x - c.a1 * y + self.z2);
        self.z2 = settle(c.b2 * x - c.a2 * y);
        y as f32
    }

    /// Forget the audio so far.
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}
