//! From floating point to whole samples. Plain rounding of quiet audio turns into distortion that
//! follows the music; noise with a triangular distribution (TPDF), added first, makes the error a
//! steady, featureless hiss instead.

/// A small, well-known random generator (Steele, Lea and Flood, 2014). It is written out here so
/// that no library update can ever change the noise, and with it the exported audio.
#[derive(Debug, Clone)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> SplitMix64 {
        SplitMix64(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// The sum of two even distributions: from -1 to 1, most often near 0.
    fn triangular(&mut self) -> f64 {
        let bits = self.next_u64();
        let unit = |half: u32| f64::from(half) / 4_294_967_296.0;
        unit((bits >> 32) as u32) - unit(bits as u32)
    }
}

/// Applies a last gain, adds the dither and rounds to samples of `bits` bits.
#[derive(Debug, Clone)]
pub struct Quantizer {
    /// Full scale, which is one step more than the largest positive sample.
    scale: f64,
    noise: SplitMix64,
    clipped: u64,
}

impl Quantizer {
    /// `bits` from 2 to 32.
    pub fn new(bits: u32, seed: u64) -> Quantizer {
        Quantizer {
            scale: 2f64.powi(bits as i32 - 1),
            noise: SplitMix64::new(seed),
            clipped: 0,
        }
    }

    /// Append the samples to `out`. A value beyond full scale becomes full scale and is counted.
    pub fn process(&mut self, samples: &[f32], gain: f64, out: &mut Vec<i32>) {
        out.reserve(samples.len());
        for &sample in samples {
            let exact = f64::from(sample) * gain * self.scale;
            let rounded = (exact + self.noise.triangular()).round();
            let limited = rounded.clamp(-self.scale, self.scale - 1.0);
            self.clipped += u64::from(limited != rounded);
            out.push(limited as i32);
        }
    }

    /// How many samples did not fit so far.
    pub fn clipped(&self) -> u64 {
        self.clipped
    }
}
