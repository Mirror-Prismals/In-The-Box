//! Behavioral checks independent of the gate implementation. This file can also
//! host the externally generated JS golden-vector test: Processor accepts the
//! same Float32 input, while snapshot exposes f64 state/readouts for comparison.

use ifs_dsp::{Params, Processor, Source};

fn input(frame: usize) -> (f32, f32) {
    let t = frame as f64 / 48_000.0;
    (
        (0.3 * (std::f64::consts::TAU * 440.0 * t).sin()) as f32,
        (0.2 * (std::f64::consts::TAU * 617.0 * t).cos()) as f32,
    )
}

#[test]
fn reset_replays_default_patch_exactly() {
    let mut processor = Processor::new(48_000.0);
    let params = Params::default();
    let mut first = [[0.0; 2]; 4096];
    for (frame, result) in first.iter_mut().enumerate() {
        let (l, r) = input(frame);
        *result = processor.process_sample(l, r, &params);
    }
    let first_state = processor.snapshot();
    processor.reset();
    for (frame, expected) in first.iter().enumerate() {
        let (l, r) = input(frame);
        assert_eq!(&processor.process_sample(l, r, &params), expected);
    }
    assert_eq!(processor.snapshot(), first_state);
}

#[test]
fn full_feedback_disconnects_input_from_the_circuit() {
    let mut silent = Processor::new(48_000.0);
    let mut driven = Processor::new(48_000.0);
    let params = Params {
        feedback: 1.0,
        wet: 1.0,
        ..Params::default()
    };
    // Wet starts at the source renderer's 0.5 and smooths toward 1. The dry
    // component can therefore differ during this test; the circuit cannot.
    for frame in 0..8192 {
        let (l, r) = input(frame);
        silent.process_sample(0.0, 0.0, &params);
        driven.process_sample(l, r, &params);
    }
    let a = silent.snapshot();
    let b = driven.snapshot();
    assert_eq!(a.amplitudes, b.amplitudes);
    assert_eq!(a.colors, b.colors);
    assert_eq!(a.concurrence, b.concurrence);
    assert_ne!(a.input_code, b.input_code);
}

#[test]
fn norm_survives_long_run_and_cnot_bypass_stays_separable() {
    for cnot in [true, false] {
        let mut processor = Processor::new(48_000.0);
        let params = Params {
            cnot,
            rate: 3999.0,
            ..Params::default()
        };
        for frame in 0..48_000 {
            let (l, r) = input(frame);
            let output = processor.process_sample(l, r, &params);
            assert!(output.iter().all(|v| v.is_finite() && v.abs() <= 0.981));
            if frame % 997 == 0 {
                let state = processor.snapshot();
                let norm: f64 = state.amplitudes.iter().map(|v| v * v).sum();
                assert!((norm - 1.0).abs() < 1e-11, "norm = {norm}");
                if !cnot {
                    assert!(
                        state.concurrence < 1e-10,
                        "concurrence = {}",
                        state.concurrence
                    );
                }
            }
        }
    }
}

#[test]
fn settled_dry_path_preserves_stereo_and_restart_fade() {
    let mut processor = Processor::new(48_000.0);
    let params = Params {
        wet: 0.0,
        ..Params::default()
    };
    // One second is more than 66 smoothing time constants. This deliberately
    // tests settled bypass: setting wet to zero does not bypass its 15 ms ramp.
    for _ in 0..48_000 {
        processor.process_sample(0.0, 0.0, &params);
    }
    let output = processor.process_sample(0.25, -0.5, &params);
    assert!((f64::from(output[0]) - 0.25 * 0.12).abs() < 1e-8);
    assert!((f64::from(output[1]) + 0.5 * 0.12).abs() < 1e-8);
    processor.reset();
    let first = processor.process_sample(0.25, -0.5, &params);
    let fade = 1.0 / (0.02 * 48_000.0);
    assert!((f64::from(first[0]) - 0.25 * 0.12 * fade).abs() < 1e-10);
    assert!((f64::from(first[1]) + 0.5 * 0.12 * fade).abs() < 1e-10);
}

#[test]
fn sample_encoding_uses_offset_binary_and_js_negative_ties() {
    let mut processor = Processor::new(48_000.0);
    let params = Params {
        source: Source::Left,
        ..Params::default()
    };
    let cases = [
        (-1.0, 0),
        (-1.0 / 8_388_608.0, 0x7f_ffff),
        (-0.5 / 8_388_608.0, 0x80_0000),
        (0.0, 0x80_0000),
        (0.5 / 8_388_608.0, 0x80_0001),
        (1.0, 0xff_ffff),
    ];
    for (value, expected) in cases {
        processor.process_sample(value, 0.0, &params);
        assert_eq!(processor.snapshot().input_code, expected);
    }
}

#[test]
fn silence_generates_audio_and_snapshot_clears_peak() {
    let mut processor = Processor::new(48_000.0);
    for _ in 0..4096 {
        processor.process_sample(0.0, 0.0, &Params::default());
    }
    let state = processor.snapshot();
    assert!(state.peak > 0.001);
    assert_eq!(state.frames, 4096);
    assert_eq!(state.input_code, 0x80_0000);
    assert_eq!(processor.snapshot().peak, 0.0);
}

#[test]
fn cnot_change_resets_circuit_before_current_sample() {
    let mut used = Processor::new(48_000.0);
    let mut fresh = Processor::new(48_000.0);
    for frame in 0..4096 {
        let (l, r) = input(frame);
        used.process_sample(l, r, &Params::default());
    }
    let params = Params {
        cnot: false,
        ..Params::default()
    };
    assert_eq!(
        used.process_sample(0.25, -0.125, &params),
        fresh.process_sample(0.25, -0.125, &params)
    );
    assert_eq!(used.snapshot(), fresh.snapshot());
}

#[test]
fn invalid_values_are_safe_and_nonfinite_params_preserve_prior_settings() {
    let mut actual = Processor::new(f64::NAN);
    let mut expected = Processor::new(48_000.0);
    let invalid = Params {
        feedback: f64::NAN,
        rate: f64::INFINITY,
        wet: f64::NEG_INFINITY,
        gain: f64::NAN,
        ..Params::default()
    };
    for _ in 0..2048 {
        assert_eq!(
            actual.process_sample(f32::NAN, f32::INFINITY, &invalid),
            expected.process_sample(0.0, 0.0, &Params::default())
        );
    }
    assert_eq!(actual.snapshot(), expected.snapshot());
    for sample_rate in [0.0, -48_000.0, f64::INFINITY, 16.0, 44_100.0, 192_000.0] {
        actual.set_sample_rate(sample_rate);
        let params = Params {
            rate: f64::MAX,
            feedback: -2.0,
            wet: 10.0,
            gain: 10.0,
            ..Params::default()
        };
        for _ in 0..2048 {
            assert!(actual
                .process_sample(f32::MAX, f32::MIN, &params)
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 0.981));
        }
        let state = actual.snapshot();
        assert!(state.amplitudes.iter().all(|v| v.is_finite()));
        let norm: f64 = state.amplitudes.iter().map(|v| v * v).sum();
        assert!((norm - 1.0).abs() < 1e-11);
    }
}
