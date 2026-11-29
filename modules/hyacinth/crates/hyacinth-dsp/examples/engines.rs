//! Render every engine through exactly the same Rack used by the plugin worker.
use hyacinth_dsp::engines::{Action, Engine, Patch, Rack};
use std::{io::Write, path::PathBuf, time::Instant};
fn main() {
    let folder = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or("dist/engine-demos".into()),
    );
    std::fs::create_dir_all(&folder).unwrap();
    let sr = 48000.;
    let mut rack = Rack::new(sr);
    for i in 0..hyacinth_dsp::engines::ENGINE_COUNT {
        let e = Engine::from_index(i);
        rack.configure(e, Patch::new(e), true);
        rack.material.configure(hyacinth_dsp::Params {
            running: true,
            ..Default::default()
        });
        rack.action(Action::Reset);
        if matches!(e, Engine::Kick | Engine::Snow) {
            rack.action(Action::Trigger(1.));
        }
        if matches!(e, Engine::Omni | Engine::Piano | Engine::Contact) {
            rack.action(Action::Note(60, true, 0.75));
        }
        let started = Instant::now();
        let mut samples = Vec::new();
        let mut peak = 0f32;
        let mut sum = 0.;
        for block in 0..750 {
            if e == Engine::Kick && block % 188 == 0 {
                rack.action(Action::Trigger(1.));
            }
            let mut out = [[0.; 2]; 256];
            rack.render(&mut out);
            for x in out {
                for v in x {
                    peak = peak.max(v.abs());
                    sum += (v as f64).powi(2);
                    samples.push((v.clamp(-1., 1.) * 32767.).round() as i16);
                }
            }
        }
        let elapsed = started.elapsed().as_secs_f64();
        let data_bytes = (samples.len() * 2) as u32;
        let path = folder.join(format!("{:02}-{}.wav", i, e.name().replace(' ', "-")));
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(data_bytes + 36).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&(sr as u32).to_le_bytes()).unwrap();
        f.write_all(&((sr as u32) * 4).to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_bytes.to_le_bytes()).unwrap();
        for v in samples {
            f.write_all(&v.to_le_bytes()).unwrap();
        }
        println!(
            "{} peak={:.4} rms={:.5} render={:.3}s/4s audio",
            e.name(),
            peak,
            (sum / (sr * 8.)).sqrt(),
            elapsed
        );
    }
}
