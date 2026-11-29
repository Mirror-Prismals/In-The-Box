use starried_dsp::{params::*, Processor};

#[test]
fn pristine_silence_matches_full_processing_through_audio_and_resets() {
    for rate in [8000., 44100., 48000., 96000., 192000.] {
        let mut full = Processor::new(rate).unwrap();
        let mut optimized = Processor::new(rate).unwrap();
        let mut random = 0x12345678u32;
        for block in 0..440 {
            if block == 12 || block == 280 {
                for (id, value) in [(QFlux, 0.78), (CMotion, 0.17), (TSize, 0.7), (TSpeed, 0.9)] {
                    full.set_parameter(id, value);
                    optimized.set_parameter(id, value);
                }
            }
            if block == 220 {
                full.command(ClearTail);
                optimized.command(ClearTail);
            }
            if block == 256 {
                full.hard_reset();
                optimized.hard_reset();
            }
            let mut left = [0.; 128];
            let mut right = [if block % 4 == 0 { -0. } else { 0. }; 128];
            if (64..192).contains(&block) || (320..400).contains(&block) {
                for i in 0..128 {
                    random ^= random << 13;
                    random ^= random >> 17;
                    random ^= random << 5;
                    left[i] = (random as f64 / 2147483648. - 1.) * 0.2;
                    right[i] = ((block * 128 + i) as f64 * 0.031).sin() * 0.3;
                }
            }
            let mut expected_left = left;
            let mut expected_right = right;
            {
                // This context always executes the complete processing graph,
                // including when all of its audio state is exactly zero.
                let mut render = full.active_block();
                for i in 0..128 {
                    let y = render.tick(expected_left[i], expected_right[i]);
                    expected_left[i] = y.l;
                    expected_right[i] = y.r;
                }
            }
            optimized.process_stereo(&mut left, &mut right);
            for i in 0..128 {
                assert_eq!(
                    left[i].to_bits(),
                    expected_left[i].to_bits(),
                    "L {rate} {block} {i}"
                );
                assert_eq!(
                    right[i].to_bits(),
                    expected_right[i].to_bits(),
                    "R {rate} {block} {i}"
                );
            }
            assert_eq!(full.state(), optimized.state());
        }
    }
}

#[test]
fn active_context_keeps_signal_history_after_a_mid_block_reset() {
    let mut p = Processor::new(48000.).unwrap();
    {
        let mut block = p.active_block();
        block.hard_reset();
        block.tick(0.5, -0.5);
    }
    assert!(p.has_signal_history());
    p.hard_reset();
    assert!(!p.has_signal_history());
}

#[test]
fn directly_exciting_an_engine_retains_its_tail() {
    let mut reference = Processor::new(48000.).unwrap();
    let mut optimized = Processor::new(48000.).unwrap();
    reference.engines_mut().0.tick(1., 0.);
    optimized.engines_mut().0.tick(1., 0.);
    assert!(optimized.has_signal_history());
    let mut peak = 0.0f64;
    let mut render = reference.active_block();
    for _ in 0..8192 {
        let expected = render.tick(0., 0.);
        let actual = optimized.tick(0., 0.);
        assert_eq!(actual.l.to_bits(), expected.l.to_bits());
        assert_eq!(actual.r.to_bits(), expected.r.to_bits());
        peak = peak.max(actual.l.abs()).max(actual.r.abs());
    }
    assert!(peak > 1e-9);
}
