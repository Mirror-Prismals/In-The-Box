//! Avalanche couples four excitable cells to the resonator. Each pulse spends
//! energy from its cell and can reach the next cell on the following sample.
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(super) struct Coeff {
    tpt: [f64; 3],
    feedback: f64,
    gain: f64,
    shape: f64,
    thresholds: [f64; 4],
    weights: [f64; 4],
    terminal: [f64; 4],
    propagation: f64,
    regeneration: f64,
    recharge: f64,
    refractory: u32,
    decay: f64,
    pressure: f64,
    coupling_hp: f64,
    output_hp: f64,
    attack: f64,
    release: f64,
    current_gain: f64,
}

impl Coeff {
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, r, drive, threshold, propagation, depth, extinction, regeneration, disorder, recovery, ..] =
            *p;
        let g = (PI * cutoff.min(0.40 * fs) / rate).tan();
        let k = 1. / (0.70710678 + 7.3 * r * r);
        let a1 = 1. / (1. + g * (g + k));
        let weights: [f64; 4] = std::array::from_fn(|j| (depth - j as f64).clamp(0., 1.));
        // A fractional depth blends the last two active cells' feedback.
        let terminal =
            std::array::from_fn(|j| weights[j] - weights.get(j + 1).copied().unwrap_or(0.));
        let thresholds = [0., 0.35, -0.27, 0.50].map(|v| threshold * (1. + disorder * v));
        let decay_time = 0.00025 + 0.010 * (1. - extinction).powi(2);
        Self {
            tpt: [a1, g * a1, g * g * a1],
            feedback: 0.45 * k * r,
            gain: 1. + 5. * drive,
            shape: 2.5 * drive,
            thresholds,
            weights,
            terminal,
            propagation: 2.2 * propagation,
            regeneration: 1.4 * regeneration,
            recharge: -(-1. / (rate * 0.75 * recovery)).exp_m1(),
            refractory: (rate * recovery).round_ties_even().max(1.) as u32,
            decay: (-1. / (rate * decay_time)).exp(),
            pressure: -(-1. / (rate * 0.00018)).exp_m1(),
            coupling_hp: -(-TAU * 22. / rate).exp_m1(),
            output_hp: -(-TAU * 5. / rate).exp_m1(),
            attack: -(-1. / (rate * 0.003)).exp_m1(),
            release: -(-1. / (rate * 0.040)).exp_m1(),
            current_gain: 1.45 / (1. + 0.45 * (depth - 1.)),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Cell {
    voltage: f64,
    charge: f64,
    pulse: f64,
    cooldown: u32,
}

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    s1: f64,
    s2: f64,
    bp: f64,
    coupling_dc: f64,
    output_dc: f64,
    envelope: f64,
    cells: [Cell; 4],
}

impl State {
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        let level = x.abs();
        let response = if level > self.envelope {
            c.attack
        } else {
            c.release
        };
        self.envelope += response * (level - self.envelope);
        let supply = (8. * self.envelope).min(1.);
        let driven = x * c.gain / (1. + c.shape * level);
        let bounded_bp = self.bp / (1. + self.bp.abs());
        let returning: f64 = c
            .terminal
            .iter()
            .zip(&self.cells)
            .map(|(t, cell)| t * cell.pulse)
            .sum();
        let seed = driven + 0.65 * bounded_bp + c.regeneration * returning;
        let mut current = 0.;
        // Reverse traversal keeps every predecessor at its previous sample.
        for j in (0..4).rev() {
            let source = if j == 0 {
                seed
            } else {
                c.propagation * c.weights[j - 1] * self.cells[j - 1].pulse
            };
            let cell = &mut self.cells[j];
            cell.charge += c.recharge * (supply - cell.charge);
            let weight = c.weights[j];
            if weight < 1e-7 {
                cell.voltage = 0.;
                cell.pulse = 0.;
                cell.cooldown = 0;
                continue;
            }
            cell.voltage += c.pressure * (source - cell.voltage);
            cell.pulse *= c.decay;
            cell.cooldown = cell.cooldown.saturating_sub(1);
            if cell.cooldown == 0
                && cell.charge >= 0.18
                && self.envelope > 1e-5
                && cell.voltage.abs() >= c.thresholds[j]
            {
                cell.pulse = if cell.voltage >= 0. {
                    cell.charge
                } else {
                    -cell.charge
                };
                cell.charge *= 0.10;
                cell.cooldown = c.refractory;
                cell.voltage *= 0.15;
            }
            current += weight * cell.pulse;
        }
        current *= c.current_gain;
        self.coupling_dc += c.coupling_hp * (current - self.coupling_dc);
        let u = driven + c.feedback * bounded_bp + current - self.coupling_dc;
        let [a1, a2, a3] = c.tpt;
        let v3 = u - self.s2;
        self.bp = a1 * self.s1 + a2 * v3;
        let lp = self.s2 + a2 * self.s1 + a3 * v3;
        self.s1 = 2. * self.bp - self.s1;
        self.s2 = 2. * lp - self.s2;
        self.output_dc += c.output_hp * (lp - self.output_dc);
        lp - self.output_dc
    }
}
