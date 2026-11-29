use realtape_dsp::Tape;
#[test]
fn matches_cpp_014_tape_all_rates() {
    let bytes = include_bytes!("fixtures/tape-014.f64le");
    let rates = [32000., 44100., 48000., 88200., 96000., 176400., 192000.];
    let latency = [127, 129, 130, 141, 148, 218, 231];
    for (r, fs) in rates.into_iter().enumerate() {
        let mut tape = Tape::new(fs);
        tape.set_seed(0x123456789);
        tape.configure(3);
        tape.set_color(0.35);
        tape.reset(0.47, 1., 293.15, 1., true);
        assert_eq!(tape.latency(), latency[r]);
        let mut max = 0f64;
        let mut error = 0.;
        for n in 0..4096 {
            if n == 1024 {
                tape.configure(0);
                tape.set_color(0.91);
            }
            if n == 2048 {
                tape.set_quality(true);
            }
            if n == 3072 {
                tape.configure(4);
            }
            let x = 0.17 * (2. * std::f64::consts::PI * 997. * n as f64 / fs).sin()
                + 0.07 * (2. * std::f64::consts::PI * 7431. * n as f64 / fs).sin()
                + if n % 713 == 0 { 0.6 } else { 0. };
            let drive = if n < 2048 { 0.47 } else { 1.11 };
            let bias = if n < 2048 { 1. } else { 0.56 };
            let temp = if n < 2048 { 293.15 } else { 375. };
            let mix = if n < 3072 { 1. } else { 0.37 };
            let y = tape.process(x, drive, bias, temp, mix, n < 3072, x.abs());
            let p = (r * 4096 + n) * 8;
            let expected = f64::from_le_bytes(bytes[p..p + 8].try_into().unwrap());
            let e = (y - expected).abs();
            max = max.max(e);
            error += e * e;
        }
        println!("fs {fs}: max {max:e}, rms {:e}", (error / 4096.).sqrt());
        assert!(max < 3e-5, "{fs}: {max}");
    }
}
