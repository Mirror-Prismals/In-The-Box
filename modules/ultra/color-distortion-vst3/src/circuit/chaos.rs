//! CHAOS / 2050. The envelope only follows the source, so the delayed
//! nonlinear return cannot keep itself powered after the source stops.
use std::f64::consts::PI;

const MAX_MEMORY: f64 = 0.020;

fn memory_size(rate: f64) -> usize {
    (MAX_MEMORY * rate).ceil() as usize + 4
}

#[derive(Default, Clone)]
pub(super) struct Coeff {
    g: f64,
    base_loss: f64,
    gain: f64,
    shape: f64,
    feedback_gain: f64,
    curve: f64,
    fold: f64,
    containment: f64,
    attack: f64,
    release: f64,
    hp: f64,
    dc: f64,
    delay: f64,
    ring_size: usize,
    ramp_samples: usize,
}

impl Coeff {
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, resonance, drive, instability, curve, memory, containment, ..] = *p;
        let ring_size = memory_size(rate);
        Self {
            g: (PI * cutoff.min(0.40 * fs) / rate).tan(),
            base_loss: 1. / (0.70710678 + 25.3 * resonance.powi(2)),
            gain: 1. + 5. * drive,
            shape: 2.5 * drive,
            feedback_gain: 2. * instability,
            curve,
            fold: 1. + 8. * curve,
            containment: 0.025 + 1.5 * containment,
            attack: -(-1. / (rate * 0.002)).exp_m1(),
            release: -(-1. / (rate * 0.035)).exp_m1(),
            hp: -(-2. * PI * 22. / rate).exp_m1(),
            dc: -(-2. * PI * 5. / rate).exp_m1(),
            delay: (memory * rate).clamp(1., ring_size as f64 - 2.),
            ring_size,
            ramp_samples: (64. * rate / fs).round().max(1.) as usize,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Core {
    s1: f64,
    s2: f64,
    env: f64,
    dc_feedback: f64,
    dc_out: f64,
    delay: f64,
    target: f64,
    step: f64,
    remaining: usize,
    position: usize,
    written: usize,
    ring_size: usize,
}

pub(super) struct State {
    core: Core,
    ring: Box<[f64]>,
}

impl Clone for State {
    fn clone(&self) -> Self {
        Self {
            core: self.core,
            ring: self.ring.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        // The two graph slots share a sample rate. Reuse the spare slot's
        // memory even when changing between active oversampling modes.
        if self.ring.len() < source.ring.len() {
            self.ring = source.ring.clone();
        } else {
            let n = source.core.written;
            self.ring[..n].copy_from_slice(&source.ring[..n]);
        }
        self.core = source.core;
    }
}

impl State {
    pub(super) fn new(fs: f64) -> Self {
        Self {
            core: Core::default(),
            ring: vec![0.; memory_size(2. * fs)].into_boxed_slice(),
        }
    }

    pub(super) fn reset(&mut self) {
        // Until the first wrap, only 0..written belongs to the current run.
        self.core = Core::default();
    }

    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        if c.ring_size == 0 {
            // An unprepared coefficient slot has no valid delay line yet.
            return 0.;
        }
        let size = c.ring_size.min(self.ring.len());
        let target = c.delay.min((size - 2) as f64);
        let s = &mut self.core;
        if s.ring_size != size {
            *s = Core {
                ring_size: size,
                delay: target,
                target,
                ..Core::default()
            };
        }
        // The original sweeps a fractional read head over each 64-frame
        // control interval, including its oversampled subframes.
        if target != s.target {
            s.target = target;
            s.remaining = c.ramp_samples;
            s.step = (target - s.delay) / s.remaining as f64;
        }
        if s.remaining != 0 {
            s.delay += s.step;
            s.remaining -= 1;
        }
        let level = x.abs();
        s.env += (if level > s.env { c.attack } else { c.release }) * (level - s.env);
        let presence = (8. * s.env).min(1.);

        // Read the old band-pass voltage before replacing the current slot.
        let index = s.position as f64 - s.delay;
        let j = index.floor();
        let fraction = index - j;
        let i = if j < 0. {
            (size as isize + j as isize) as usize
        } else {
            j as usize
        };
        let next = if i + 1 == size { 0 } else { i + 1 };
        let read = |i| if i < s.written { self.ring[i] } else { 0. };
        let old = (1. - fraction) * read(i) + fraction * read(next);
        if s.remaining == 0 {
            s.delay = s.target;
        }

        let soft = old / (1. + old.abs());
        let shaped = (1. - c.curve) * soft + c.curve * (c.fold * old).sin();
        let feedback = presence * c.feedback_gain * shaped;
        s.dc_feedback += c.hp * (feedback - s.dc_feedback);
        let driven = x * c.gain / (1. + c.shape * level) + feedback - s.dc_feedback;
        let energy = s.s1 * s.s1 + s.s2 * s.s2;
        let loss = c.base_loss + c.containment * energy / (1. + energy);
        let bp = (s.s1 + c.g * (driven - s.s2)) / (1. + c.g * (c.g + loss));
        let lp = s.s2 + c.g * bp;
        s.s1 = 2. * bp - s.s1;
        s.s2 = 2. * lp - s.s2;
        self.ring[s.position] = bp;
        s.position += 1;
        s.written = s.written.max(s.position);
        if s.position == size {
            s.position = 0;
        }
        s.dc_out += c.dc * (lp - s.dc_out);
        lp - s.dc_out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_handoff_reuses_the_delay_and_reset_forgets_its_contents() {
        let fs = 48_000.;
        let mut source = State::new(fs);
        let mut spare = State::new(fs);
        let original = spare.ring.as_ptr();
        let mut p = [
            800., 0.85, 0.30, 0.60, 0.60, 0.001, 0.30, 1., -12., 0., 0., 0.,
        ];
        let mut c = Coeff::new(&p, fs, fs * 2.);
        for n in 0..4096 {
            if n == 64 {
                p[5] = 0.0024;
                c = Coeff::new(&p, fs, fs * 2.);
            }
            if n == 117 || n == 3001 {
                // Copy once during a delay ramp and once after wraparound.
                spare.clone_from(&source);
                assert_eq!(original, spare.ring.as_ptr());
            }
            let x = 0.28 * (n as f64 * 0.053).sin();
            let y = source.tick(x, &c);
            if n >= 117 {
                assert_eq!(y, spare.tick(x, &c));
            }
        }
        spare.reset();
        let mut fresh = State::new(fs);
        for n in 0..4096 {
            let x = if n == 0 { 1. } else { 0. };
            assert_eq!(fresh.tick(x, &c), spare.tick(x, &c));
        }
    }
}
