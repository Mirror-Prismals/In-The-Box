//! Load 2050. The core and its downstream RC load share one implicit solve.
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(super) struct State {
    // Trapezoid storage, followed by the physical voltages and currents.
    si: f64,
    sv: f64,
    sw: f64,
    i: f64,
    v: f64,
    w: f64,
    j: f64,
    core_pressure: f64,
    load_pressure: f64,
    output_dc: f64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Coeff {
    g_base: f64,
    k_base: f64,
    loading: f64,
    coupling: f64,
    voltage_weight: f64,
    current_weight: f64,
    bias: f64,
    gain: f64,
    shape: f64,
    attack: f64,
    release: f64,
    output_hp: f64,
}

impl Coeff {
    #[allow(clippy::approx_constant)] // Preserve the reference's rounded damping constant.
    pub(super) fn new(p: &[f64; 12], fs: f64, rate: f64) -> Self {
        let [cutoff, resonance, drive, loading, coupling, response, bias, recovery, ..] = *p;
        Self {
            g_base: (PI * cutoff.min(0.40 * fs) / rate).tan(),
            k_base: 1.0 / (0.70710678 + 7.3 * resonance.powi(2)),
            loading,
            coupling: 2.0 * loading * coupling,
            voltage_weight: 1.0 - response,
            current_weight: response,
            bias: 0.7 * bias,
            gain: 1.0 + 5.0 * drive,
            shape: 2.5 * drive,
            attack: -(-1.0 / (rate * 0.003)).exp_m1(),
            release: -(-1.0 / (rate * recovery)).exp_m1(),
            output_hp: -(-TAU * 5.0 / rate).exp_m1(),
        }
    }

    #[inline]
    fn stress(&self, voltage: f64, current: f64, pressure: &mut f64) -> f64 {
        // Bias changes sensitivity to each polarity without adding a voltage source.
        let sense = self.voltage_weight * voltage.abs()
            + self.current_weight * current.abs()
            + self.bias * (self.voltage_weight * voltage + self.current_weight * current);
        let fast = sense / (0.24 + sense);
        let speed = if fast > *pressure {
            self.attack
        } else {
            self.release
        };
        *pressure += speed * (fast - *pressure);
        self.loading * (0.55 * fast + 0.45 * *pressure)
    }
}

impl State {
    #[inline]
    pub(super) fn tick(&mut self, x: f64, c: &Coeff) -> f64 {
        let main = c.stress(self.v, self.i, &mut self.core_pressure);
        let load = c.stress(self.w, self.j, &mut self.load_pressure);
        let g = c.g_base / (1.0 + 5.0 * main);
        let k = c.k_base + 0.8 * main;
        let conductance = 1.4 / (1.0 + 4.0 * load);
        let u = x * c.gain / (1.0 + c.shape * x.abs());

        // Solve for V with the load connected so its current affects this sample.
        let d = 1.0 + g * k;
        let inv_load = 1.0 / (1.0 + g * conductance);
        let h = conductance * inv_load;
        let gh = g * c.coupling * h;
        let e = 1.0 + gh;
        let a = self.si + g * u;
        let b = self.sv + gh * self.sw;
        self.v = (d * b + g * a) / (d * e + g * g);
        self.i = (a - g * self.v) / d;
        self.w = (self.sw + g * conductance * self.v) * inv_load;
        self.j = conductance * (self.v - self.w);
        self.si = 2.0 * self.i - self.si;
        self.sv = 2.0 * self.v - self.sv;
        self.sw = 2.0 * self.w - self.sw;
        self.output_dc += c.output_hp * (self.v - self.output_dc);
        self.v - self.output_dc
    }
}
