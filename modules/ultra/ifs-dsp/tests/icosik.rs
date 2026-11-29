use ifs_dsp::{ColorEncoding, Params, Processor};

#[test]
fn icosik_generates_bounded_deterministic_audio_and_changes_the_feedback_state() {
    for sr in [8000.0, 44100.0, 48000.0, 96000.0] {
        let params = Params { wet: 1.0, feedback: 1.0, gain: 0.35, ..Params::default() };
        let mut a = Processor::new_with_params(sr, &params);
        let mut b = Processor::new_with_params(sr, &params);
        let mut rgb = Processor::new_with_params(sr, &params);
        a.set_color_encoding(ColorEncoding::Icosik);
        b.set_color_encoding(ColorEncoding::Icosik);
        let mut nonzero = false;
        let mut differs = false;
        for _ in 0..12000 {
            let out = a.process_sample(0.0, 0.0, &params);
            assert_eq!(out, b.process_sample(0.0, 0.0, &params));
            assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 0.98));
            nonzero |= out.iter().any(|x| x.abs() > 0.001);
            differs |= out != rgb.process_sample(0.0, 0.0, &params);
        }
        assert!(nonzero && differs);
        assert_ne!(a.snapshot().amplitudes, rgb.snapshot().amplitudes);
        let state = a.snapshot();
        assert!(state.colors.iter().all(|x| {
            *x <= 165.0 / 255.0 && (*x * 255.0 - (*x * 255.0).round()).abs() < 1e-12
        }));
        a.reset();
        b.reset();
        for _ in 0..256 {
            assert_eq!(a.process_sample(0.0, 0.0, &params), b.process_sample(0.0, 0.0, &params));
        }
    }
}

#[test]
fn changing_encoding_preserves_history_and_reset_retains_the_selection() {
    let params = Params { wet: 1.0, ..Params::default() };
    let mut p = Processor::new_with_params(48000.0, &params);
    for _ in 0..1500 {
        p.process_sample(0.15, -0.20, &params);
    }
    let before = p.snapshot();
    p.set_color_encoding(ColorEncoding::Icosik);
    let after = p.snapshot();
    assert_eq!(before.amplitudes, after.amplitudes);
    assert_eq!(before.frames, after.frames);
    assert_eq!(after.colors, ColorEncoding::Icosik.readout_colors(before.colors));
    p.set_color_encoding(ColorEncoding::Rgb);
    assert_eq!(p.snapshot().colors, before.colors);
    p.set_color_encoding(ColorEncoding::Icosik);
    p.reset();
    let mut fresh = Processor::new_with_params(48000.0, &params);
    fresh.set_color_encoding(ColorEncoding::Icosik);
    for _ in 0..256 {
        assert_eq!(p.process_sample(0.1, 0.2, &params), fresh.process_sample(0.1, 0.2, &params));
    }
}
