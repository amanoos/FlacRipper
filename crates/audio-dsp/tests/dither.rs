//! Dither statistics, rounding and the ends of the range.

use audio_dsp::{db_to_gain, gain_to_db, peak, Quantizer, SplitMix64};

#[test]
fn the_generator_gives_its_published_sequence() {
    let mut g = SplitMix64::new(1_234_567);
    let got: Vec<u64> = (0..5).map(|_| g.next_u64()).collect();
    assert_eq!(
        got,
        [
            6_457_827_717_110_365_317,
            3_203_168_211_198_807_973,
            9_817_491_932_198_370_423,
            4_593_380_528_125_082_431,
            16_408_922_859_458_223_821
        ]
    );
}

/// Mean 0 and a total error of 1/4 step squared (1/6 from the dither, 1/12 from the rounding),
/// whatever the exact value: that independence is what dither is for.
#[test]
fn the_error_has_the_same_size_for_every_value() {
    for bits in [16u32, 24] {
        let step = 1.0 / f64::from(1u32 << (bits - 1));
        for fraction in [0.0, 0.25, 0.5, 0.8] {
            let value = (100.0 + fraction) * step;
            let count = 400_000;
            let mut out = Vec::new();
            Quantizer::new(bits, 42).process(&vec![value as f32; count], 1.0, &mut out);
            let errors: Vec<f64> = out
                .iter()
                .map(|&s| f64::from(s) - 100.0 - fraction)
                .collect();
            let mean = errors.iter().sum::<f64>() / count as f64;
            let power = errors.iter().map(|e| e * e).sum::<f64>() / count as f64;
            assert!(mean.abs() < 0.005, "{bits} bits, {fraction}: mean {mean}");
            assert!(
                (power - 0.25).abs() < 0.005,
                "{bits} bits, {fraction}: {power}"
            );
            assert!(errors.iter().all(|e| e.abs() <= 1.5));
        }
    }
}

#[test]
fn a_seed_always_gives_the_same_samples_and_another_seed_others() {
    let audio = vec![0.1f32; 1_000];
    let run = |seed| {
        let mut out = Vec::new();
        Quantizer::new(16, seed).process(&audio, 1.0, &mut out);
        out
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
    // Computed apart from this code: it changes only if the audio of every export would change.
    let recorded = [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1, -1, 0, 1, 0, 1,
        1, 0, 0, 0, 0, 0, 0, 1, 0, 0,
    ];
    let mut zeros = Vec::new();
    Quantizer::new(16, 1).process(&[0.0; 40], 1.0, &mut zeros);
    assert_eq!(zeros, recorded);
}

#[test]
fn the_noise_runs_on_from_block_to_block() {
    let audio = vec![0.1f32; 1_000];
    let (mut whole, mut pieces) = (Vec::new(), Vec::new());
    Quantizer::new(24, 9).process(&audio, 0.5, &mut whole);
    let mut q = Quantizer::new(24, 9);
    audio
        .chunks(37)
        .for_each(|b| q.process(b, 0.5, &mut pieces));
    assert_eq!(whole, pieces);
}

#[test]
fn values_beyond_full_scale_are_held_there_and_counted() {
    for (bits, max) in [(16, 32_767), (24, 8_388_607)] {
        let mut q = Quantizer::new(bits, 3);
        let mut out = Vec::new();
        q.process(&[2.0, -2.0, 1.5, 0.0, 0.5], 1.0, &mut out);
        assert_eq!((out[0], out[1], out[2]), (max, -max - 1, max));
        assert_eq!(q.clipped(), 3);
        assert!(out[3].abs() <= 1 && (out[4] - (max + 1) / 2).abs() <= 1);
    }
}

#[test]
fn peak_and_decibels() {
    assert_eq!(peak(&[0.1, -0.7, 0.5]), 0.7);
    assert_eq!(peak(&[]), 0.0);
    assert!((db_to_gain(-6.0206) - 0.5).abs() < 1e-5);
    assert!((gain_to_db(db_to_gain(-1.0)) + 1.0).abs() < 1e-12);
}
