use realtape_dsp::Tape;
fn main() {
    for fs in [48000., 96000., 192000.] {
        let mut t = Tape::new(fs);
        t.set_seed(0x123456789);
        t.configure(3);
        t.set_color(0.35);
        t.reset(0.47, 1., 293.15, 1., true);
        let mut signal = [0.; 4096];
        for (i, x) in signal.iter_mut().enumerate() {
            *x = 0.17 * (2. * std::f64::consts::PI * 997. * i as f64 / fs).sin()
                + 0.07 * (2. * std::f64::consts::PI * 7431. * i as f64 / fs).sin();
        }
        let mut sum = 0.;
        let before = std::time::Instant::now();
        for i in 0..1048576 {
            sum += t.process(
                signal[i & 4095],
                0.47,
                1.,
                293.15,
                1.,
                true,
                signal[i & 4095].abs(),
            );
        }
        println!("{} {:.6} {:.9}", fs, before.elapsed().as_secs_f64(), sum);
    }
}
