//! Render only the supplied model: no input, external oscillator or MIDI.
use hyacinth_dsp::{Params, Renderer};
use std::{io::Write, time::Instant};
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or("dist".into()));
    std::fs::create_dir_all(&dir).unwrap();
    let sr = 48000u32;
    for demo in [false, true] {
        let mut r = Renderer::new(sr as f64);
        r.configure(Params {
            running: true,
            ..Params::default()
        });
        let mut data = Vec::new();
        let started = Instant::now();
        for i in 0..sr * 8 {
            if demo {
                if i == sr * 2 {
                    r.quiet();
                }
                if i == sr * 3 {
                    r.strike(1);
                }
                if i == sr * 5 {
                    r.reset();
                }
                if i == sr * 6 {
                    r.strike(1);
                }
            }
            let y = r.step();
            assert!(!r.fault);
            for x in y {
                data.extend_from_slice(&((x * 32767.) as i16).to_le_bytes());
            }
        }
        let path = dir.join(if demo {
            "hyacinth-memory-demo.wav"
        } else {
            "hyacinth-sustain.wav"
        });
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data.len() as u32).to_le_bytes())
            .unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&2u16.to_le_bytes()).unwrap();
        f.write_all(&sr.to_le_bytes()).unwrap();
        f.write_all(&(sr * 4).to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
        f.write_all(&data).unwrap();
        println!(
            "{}: 8 seconds rendered in {:.3} seconds",
            path.display(),
            started.elapsed().as_secs_f64()
        );
    }
}
