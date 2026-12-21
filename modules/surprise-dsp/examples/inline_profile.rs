use std::{sync::Arc, time::Instant};
use surprise_dsp::{MeterBus, Processor, Settings, Window, HOP};
fn profile(name: &str, block: usize, settings: [Settings; 2], window: Window) {
    let settings = settings.map(|mut s| {
        s.window = window;
        s
    });
    let mut processors = settings.map(|_| {
        Processor::with_maximum_block(48000., false, block, Arc::new(MeterBus::default()))
    });
    assert!(processors
        .iter()
        .zip(settings)
        .all(|(p, s)| p.is_inline(s.kind())));
    let frames = HOP * 1500;
    let input: Vec<[f32; 2]> = (0..frames)
        .map(|i| {
            [
                0.2 * (i as f32 * 0.131).sin(),
                0.13 * (i as f32 * 0.071).cos(),
            ]
        })
        .collect();
    let mut times = Vec::with_capacity(frames / block);
    for start in (0..frames).step_by(block) {
        let t = Instant::now();
        for sample in &input[start..(start + block).min(frames)] {
            for i in 0..2 {
                std::hint::black_box(processors[i].frame(*sample, settings[i]));
            }
        }
        if start > HOP * 100 {
            times.push(t.elapsed().as_secs_f64() * 1e6);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "{name}: {block}-frame budget {:.1} us, callback p99 {:.1} us, max {:.1} us",
        block as f64 / 48000. * 1e6,
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
}
fn main() {
    for window in [Window::Small, Window::Medium, Window::Original] {
        println!("Analysis window: {} samples", window.samples());
        run_window(window);
    }
}
fn run_window(window: Window) {
    profile(
        "Gravity + Gravity",
        64,
        [Settings::gravity(gravity_dsp::PRESETS[1]); 2],
        window,
    );
    profile(
        "Thermal/Plasma + Temporal/Liquid",
        128,
        [
            Settings::thermal(thermal_dsp::PRESETS[3], 0),
            Settings::temporal(temporal_dsp::PRESETS[3]),
        ],
        window,
    );
    profile(
        "Thermal/Plasma pair",
        128,
        [Settings::thermal(thermal_dsp::PRESETS[3], 0); 2],
        window,
    );
}
