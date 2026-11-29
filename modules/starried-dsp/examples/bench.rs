use starried_dsp::{params::*, Processor};
use std::{hint::black_box, time::Instant};

fn settings(name: &str) -> Values {
    let mut v = if name == "original" {
        original_values()
    } else {
        default_values()
    };
    if let Some(engine) = ["q", "r", "t"].iter().position(|&s| name == s) {
        for i in 0..3 {
            v[BranchEnabled0 + i] = if i == engine { 1. } else { 0. };
        }
    }
    if name == "moving" {
        v[CDrive] = 0.9;
        v[QFlux] = 0.9;
        v[THeat] = 0.9;
        v[TMotion] = 0.9;
    }
    v
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let name = args.get(1).map(String::as_str).unwrap_or("default");
    let rounds: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(7);
    let blocks: usize = args.get(3).and_then(|x| x.parse().ok()).unwrap_or(2048);
    let sr = 48000.;
    let block = 512;
    let input: Vec<[f64; 2]> = (0..block * 64)
        .map(|i| {
            let t = i as f64;
            [
                0.18 * (t * 0.047).sin() + 0.027 * (t * 1.37).cos(),
                0.16 * (t * 0.039).cos() + 0.021 * (t * 1.91).sin(),
            ]
        })
        .collect();
    let mut times = Vec::new();
    let mut checksum = 0.;
    for _ in 0..rounds {
        let mut p = Processor::new(sr).unwrap();
        p.set_values(settings(name)).unwrap();
        p.hard_reset();
        let mut left = [0.; 512];
        let mut right = [0.; 512];
        for b in 0..128 {
            for i in 0..block {
                let x = input[(b % 64) * block + i];
                left[i] = x[0];
                right[i] = x[1];
            }
            p.process_stereo(&mut left, &mut right);
        }
        let start = Instant::now();
        for b in 0..blocks {
            for i in 0..block {
                let x = input[(b % 64) * block + i];
                left[i] = x[0];
                right[i] = x[1];
            }
            p.process_stereo(black_box(&mut left), black_box(&mut right));
            checksum += black_box(left[b % 512] + right[b % 512]);
        }
        times.push(start.elapsed().as_secs_f64());
    }
    times.sort_by(f64::total_cmp);
    let secs = times[times.len() / 2];
    println!("{{\"scenario\":\"{name}\",\"sample_rate\":48000,\"buffer\":512,\"blocks\":{blocks},\"rounds\":{rounds},\"median_seconds\":{secs},\"realtime_percent\":{},\"runs_seconds\":{times:?},\"checksum\":{checksum}}}", secs / (blocks * block) as f64 * sr * 100.);
}
