//! The equaliser against theory. The expected response comes from the analogue prototypes the
//! cookbook starts from, evaluated at the warped frequency, not from the cookbook's coefficient
//! formulas, so a slip in those cannot hide.

use std::f64::consts::{PI, TAU};

use audio_dsp::{gain_to_db, Band, Chain, Coefficients, FilterKind};

const RATE: f64 = 44_100.0;

const KINDS: [FilterKind; 7] = [
    FilterKind::Peaking,
    FilterKind::LowShelf,
    FilterKind::HighShelf,
    FilterKind::LowPass,
    FilterKind::HighPass,
    FilterKind::Notch,
    FilterKind::BandPass,
];

/// |H(s)| of the prototype at `hz`; a polynomial in s = jx is (c0 - c2 x^2) + j c1 x.
fn theory_db(band: &Band, hz: f64) -> f64 {
    let x = (PI * hz / RATE).tan() / (PI * band.frequency_hz / RATE).tan();
    let size = |[c2, c1, c0]: [f64; 3]| (c0 - c2 * x * x).hypot(c1 * x);
    let a = 10f64.powf(band.gain_db / 40.0);
    let q = band.q;
    let r = a.sqrt() / q;
    let pole = [1.0, 1.0 / q, 1.0];
    let (factor, top, bottom) = match band.kind {
        FilterKind::Peaking => (1.0, [1.0, a / q, 1.0], [1.0, 1.0 / (a * q), 1.0]),
        FilterKind::LowShelf => (a, [1.0, r, a], [a, r, 1.0]),
        FilterKind::HighShelf => (a, [a, r, 1.0], [1.0, r, a]),
        FilterKind::LowPass => (1.0, [0.0, 0.0, 1.0], pole),
        FilterKind::HighPass => (1.0, [1.0, 0.0, 0.0], pole),
        FilterKind::Notch => (1.0, [1.0, 0.0, 1.0], pole),
        FilterKind::BandPass => (1.0, [0.0, 1.0 / q, 0.0], pole),
    };
    gain_to_db(factor * size(top) / size(bottom))
}

/// Play a sine through the chain and measure what comes out, once it has settled.
fn measured_db(chain: &mut Chain, hz: f64) -> f64 {
    let settle = 44_100;
    let window = 44_100; // a whole number of periods for a whole number of hertz
    let amplitude = 0.25;
    let mut audio: Vec<f32> = (0..settle + window)
        .flat_map(|i| {
            let v = (TAU * hz * i as f64 / RATE).sin() * amplitude;
            [v as f32, v as f32]
        })
        .collect();
    chain.reset();
    chain.process(&mut audio);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, frame) in audio.as_chunks::<2>().0.iter().enumerate().skip(settle) {
        let (sin, cos) = (TAU * hz * i as f64 / RATE).sin_cos();
        re += f64::from(frame[0]) * cos;
        im += f64::from(frame[0]) * sin;
    }
    gain_to_db(re.hypot(im) * 2.0 / window as f64 / amplitude)
}

#[test]
fn every_filter_type_has_the_response_of_its_prototype() {
    let mut checked = 0;
    for kind in KINDS {
        for (frequency_hz, gain_db, q) in [
            (80.0, 1.0, 0.7),
            (250.0, -12.0, 1.0),
            (3000.0, 12.0, 4.0),
            (15_000.0, 6.0, 0.5),
        ] {
            let band = Band {
                kind,
                frequency_hz,
                gain_db,
                q,
            };
            let mut chain = Chain::new(RATE, 0.0, &[band], 0.0);
            for hz in [
                20.0, 80.0, 250.0, 1000.0, 3000.0, 9000.0, 15_000.0, 20_000.0,
            ] {
                let want = theory_db(&band, hz);
                if want < -60.0 {
                    continue; // the bottom of a notch: only its depth, not its value, matters
                }
                let got = measured_db(&mut chain, hz);
                assert!(
                    (got - want).abs() < 0.1,
                    "{band:?} at {hz} Hz: {got} dB, expected {want}"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 180, "{checked}");
}

#[test]
fn a_notch_removes_its_frequency() {
    let band = Band {
        kind: FilterKind::Notch,
        frequency_hz: 1000.0,
        gain_db: 0.0,
        q: 1.0,
    };
    assert!(measured_db(&mut Chain::new(RATE, 0.0, &[band], 0.0), 1000.0) < -100.0);
}

#[test]
fn bands_and_gains_add_up() {
    let bands = [
        Band {
            kind: FilterKind::LowShelf,
            frequency_hz: 80.0,
            gain_db: 1.0,
            q: 0.7,
        },
        Band {
            kind: FilterKind::Peaking,
            frequency_hz: 250.0,
            gain_db: 0.5,
            q: 1.0,
        },
    ];
    let mut chain = Chain::new(RATE, -3.0, &bands, 2.0);
    for hz in [40.0, 250.0, 5000.0] {
        let want = -1.0 + bands.iter().map(|b| theory_db(b, hz)).sum::<f64>();
        assert!((measured_db(&mut chain, hz) - want).abs() < 0.1);
    }
}

fn noise(frames: usize) -> Vec<f32> {
    let mut rng = audio_dsp::SplitMix64::new(5);
    (0..frames * 2)
        .map(|_| (rng.next_u64() as i32 as f32) / 2f32.powi(32))
        .collect()
}

#[test]
fn every_corner_of_the_allowed_range_is_stable() {
    for kind in KINDS {
        for frequency_hz in [20.0, 20_000.0] {
            for gain_db in [-12.0, 12.0] {
                for q in [0.1, 10.0] {
                    let band = Band {
                        kind,
                        frequency_hz,
                        gain_db,
                        q,
                    };
                    let c = Coefficients::new(&band, RATE);
                    // Both poles inside the unit circle.
                    assert!(
                        c.a2.abs() < 1.0 && c.a1.abs() < 1.0 + c.a2,
                        "{band:?} {c:?}"
                    );
                    let mut chain = Chain::new(RATE, 0.0, &[band], 0.0);
                    let mut audio = noise(20_000);
                    chain.process(&mut audio);
                    let loudest = audio_dsp::peak(&audio);
                    assert!(loudest.is_finite() && loudest < 8.0, "{band:?}: {loudest}");
                    // Then silence: it must die away completely.
                    let mut silence = vec![0.0; 2 * 44_100 * 25];
                    chain.process(&mut silence);
                    assert!(silence[silence.len() - 200..]
                        .iter()
                        .all(|s| s.abs() < 1e-9));
                }
            }
        }
    }
}

fn warm() -> Chain {
    let band = |kind, frequency_hz, gain_db, q| Band {
        kind,
        frequency_hz,
        gain_db,
        q,
    };
    Chain::new(
        RATE,
        -3.0,
        &[
            band(FilterKind::LowShelf, 80.0, 1.0, 0.7),
            band(FilterKind::Peaking, 250.0, 0.5, 1.0),
            band(FilterKind::HighShelf, 8000.0, 0.5, 0.7),
        ],
        0.0,
    )
}

#[test]
fn how_the_audio_is_cut_into_blocks_changes_nothing() {
    let input = noise(10_000);
    let mut whole = input.clone();
    warm().process(&mut whole);
    for frames in [1, 7, 512, 4096, 9999] {
        let mut chain = warm();
        let mut pieces = input.clone();
        for block in pieces.chunks_mut(frames * 2) {
            chain.process(block);
        }
        assert!(pieces == whole, "blocks of {frames}");
    }
}

#[test]
fn a_reset_chain_behaves_like_a_new_one() {
    let mut chain = warm();
    chain.process(&mut noise(500));
    chain.reset();
    let (mut again, mut fresh) = (noise(500), noise(500));
    chain.process(&mut again);
    warm().process(&mut fresh);
    assert!(again == fresh);
}

#[test]
fn the_channels_do_not_reach_each_other() {
    let mut left_only = noise(5_000);
    left_only
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .for_each(|f| f[1] = 0.0);
    let mut both = noise(5_000);
    warm().process(&mut left_only);
    warm().process(&mut both);
    assert!(left_only.as_chunks::<2>().0.iter().all(|f| f[1] == 0.0));
    assert!(left_only
        .as_chunks::<2>()
        .0
        .iter()
        .zip(both.as_chunks::<2>().0)
        .all(|(a, b)| a[0] == b[0]));
}

#[test]
fn a_chain_with_nothing_to_do_changes_nothing() {
    let mut audio = noise(1_000);
    Chain::new(RATE, 0.0, &[], 0.0).process(&mut audio);
    assert!(audio == noise(1_000));
}
