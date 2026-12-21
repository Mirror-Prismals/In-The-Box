use std::time::Instant;
use surprise_dsp::{Hop, HOP};
fn run(name: &str, mut process: impl FnMut(&Hop, &mut Hop), warm: usize, count: usize) {
    let mut seed = 18u64;
    let mut x = [[0.; 2]; HOP];
    let mut y = [[0.; 2]; HOP];
    let mut times = Vec::with_capacity(count);
    for hop in 0..warm + count {
        for s in &mut x {
            for v in s {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                *v = (((seed >> 32) as u32 as f64 / u32::MAX as f64 - 0.5) * 0.2) as f32;
            }
        }
        let start = Instant::now();
        process(&x, &mut y);
        if hop >= warm {
            times.push(start.elapsed().as_secs_f64() * 1e6);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{name}: median {:.1} us, p99 {:.1} us, max {:.1} us",
        times[count / 2],
        times[count * 99 / 100],
        times[count - 1]
    );
}
fn main() {
    let fs = 48000.;
    let p = surprise_dsp::PRESETS[1];
    let mut c = surprise_dsp::Core::new(fs, p);
    run(
        "Surprise/full 12s noise history",
        |x, y| c.process_hop(x, p, y),
        1400,
        1400,
    );
    let p = thermal_dsp::PRESETS[3];
    let mut c = thermal_dsp::Core::new(fs, p);
    run("Thermal/Plasma", |x, y| c.process_hop(x, p, y), 100, 1400);
    let p = gravity_dsp::PRESETS[1];
    let mut c = gravity_dsp::Core::new(fs, p);
    run(
        "Gravity/broadband",
        |x, y| c.process_hop(x, p, y),
        100,
        1400,
    );
    let p = temporal_dsp::PRESETS[3];
    let mut c = temporal_dsp::Core::new(fs, p);
    run("Temporal/Liquid", |x, y| c.process_hop(x, p, y), 200, 1400);
}
