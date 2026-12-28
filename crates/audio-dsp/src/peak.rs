/// The largest absolute sample value in a block; 1.0 is full scale. Peaks between the samples
/// (true peak) can be higher and are not measured.
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |max, s| max.max(s.abs()))
}
