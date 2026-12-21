use crate::s_delay::Delay;
use std::f64::consts::PI;

#[derive(Clone, Copy, Default)]
struct Allpass {
    state: f64,
}
impl Allpass {
    fn tick(&mut self, x: f64, a: f64) -> f64 {
        let y = self.state - a * x;
        self.state = x + a * y;
        y
    }
}
struct Bank {
    delays: [Delay; 4],
    diffusion: [[Allpass; 8]; 4],
    damped: [f64; 4],
}
impl Bank {
    fn new(sr: f64) -> Self {
        Self {
            delays: std::array::from_fn(|_| Delay::new((sr * 0.66) as usize)),
            diffusion: [[Allpass::default(); 8]; 4],
            damped: [0.; 4],
        }
    }
    fn read(&mut self, times: [f64; 4], p: &[f64; 32], sr: f64) -> [f64; 4] {
        let damping = 1. - (-2. * PI * p[4].min(sr * 0.4) / sr).exp();
        let mut y = [0.; 4];
        for (i, value) in y.iter_mut().enumerate() {
            let mut v = self.delays[i].read(times[i] * sr * 0.001);
            for ap in &mut self.diffusion[i] {
                v = ap.tick(v, p[3] * 0.007);
            }
            self.damped[i] += damping * (v - self.damped[i]);
            *value = self.damped[i];
        }
        y
    }
    fn scatter(y: [f64; 4], coupling: f64) -> [f64; 4] {
        let angle = coupling * 0.01 * PI * 0.25;
        let (sn, cs) = angle.sin_cos();
        let pairs = [
            cs * y[0] + sn * y[1],
            cs * y[1] - sn * y[0],
            cs * y[2] + sn * y[3],
            cs * y[3] - sn * y[2],
        ];
        [
            cs * pairs[0] + sn * pairs[2],
            cs * pairs[1] + sn * pairs[3],
            cs * pairs[2] - sn * pairs[0],
            cs * pairs[3] - sn * pairs[1],
        ]
    }
    fn write(&mut self, x: [f64; 2], feedback: [f64; 4], times: [f64; 4], p: &[f64; 32]) {
        let excite = p[10] * 0.03;
        for i in 0..4 {
            let loss = 10_f64.powf(-3. * times[i] * 0.001 / p[1]);
            let pan = i as f64 / 3.;
            let left = (pan * PI * 0.5).cos();
            let right = (pan * PI * 0.5).sin();
            let injection = (x[0] * left + x[1] * right)
                * (0.25 + 0.75 * (1. - (i as f64 - excite).abs() / 3.));
            let input = if p[12] > 0. {
                let drive = 1. + p[12] * 0.04;
                (injection * drive).tanh() / drive
            } else {
                injection
            };
            self.delays[i].push(input + feedback[i] * loss);
        }
    }
    fn stereo(y: [f64; 4], p: &[f64; 32]) -> [f64; 2] {
        let listen = p[11] * 0.03;
        let mut wet = [0.; 2];
        for i in 0..4 {
            let pan = i as f64 / 3.;
            let left = (pan * PI * 0.5).cos();
            let right = (pan * PI * 0.5).sin();
            let weight = 0.25 + 0.75 * (1. - (i as f64 - listen).abs() / 3.);
            wet[0] += y[i] * left * weight * 0.65;
            wet[1] += y[i] * right * weight * 0.65;
        }
        wet
    }
    fn mono(y: [f64; 4], p: &[f64; 32]) -> f64 {
        let wet = Self::stereo(y, p);
        (wet[0] + wet[1]) * 0.5
    }
    fn reset(&mut self) {
        for delay in &mut self.delays {
            delay.reset();
        }
        self.diffusion = [[Allpass::default(); 8]; 4];
        self.damped = [0.; 4];
    }
}

pub struct ResonatorModes {
    single: Bank,
    lanes: [Bank; 2],
    pair_mix: f64,
    ping_mix: f64,
}
impl ResonatorModes {
    pub fn new(sr: f64) -> Self {
        Self {
            single: Bank::new(sr),
            lanes: std::array::from_fn(|_| Bank::new(sr)),
            pair_mix: 0.,
            ping_mix: 0.,
        }
    }
    pub fn levels(&self)->[[f64;4];3]{[self.single.damped,self.lanes[0].damped,self.lanes[1].damped]}
    pub fn reset(&mut self) {
        self.single.reset();
        for b in &mut self.lanes {
            b.reset();
        }
        self.pair_mix = 0.;
        self.ping_mix = 0.;
    }
    pub fn tick(&mut self, x: [f64; 2], p: &[f64; 32], sr: f64, first: bool) -> [f64; 2] {
        let mode = p[14].round() as usize;
        let pair_target = if mode == 0 { 0. } else { 1. };
        let ping_target = if mode == 2 { 1. } else { 0. };
        if first {
            self.pair_mix = pair_target;
            self.ping_mix = ping_target;
        } else {
            let step = 1. / (sr * 0.02);
            self.pair_mix += (pair_target - self.pair_mix).clamp(-step, step);
            self.ping_mix += (ping_target - self.ping_mix).clamp(-step, step);
        }
        let left = std::array::from_fn(|i| p[6 + i] + p[15]);
        let right = std::array::from_fn(|i| p[17 + i] + p[16]);
        let y = self.single.read(left, p, sr);
        self.single.write(x, Bank::scatter(y, p[2]), left, p);
        let wet = Bank::stereo(y, p);
        let mid = (wet[0] + wet[1]) * 0.5;
        let side = (wet[0] - wet[1]) * 0.5 * p[5] * 0.01;
        let single = [mid + side, mid - side];

        // Both banks read before either bank is written. Dual feeds each
        // bank's own returns back to it. Ping-pong swaps those returns.
        let returns = [
            self.lanes[0].read(left, p, sr),
            self.lanes[1].read(right, p, sr),
        ];
        let scattered = returns.map(|v| Bank::scatter(v, p[2]));
        let mono = (x[0] + x[1]) * 0.5;
        for c in 0..2 {
            let source = if c == 0 { mono } else { 0. };
            let input = x[c] + self.ping_mix * (source - x[c]);
            let feedback = std::array::from_fn(|i| {
                scattered[c][i] + self.ping_mix * (scattered[1 - c][i] - scattered[c][i])
            });
            self.lanes[c].write(
                [input, input],
                feedback,
                if c == 0 { left } else { right },
                p,
            );
        }
        let paired = returns.map(|v| Bank::mono(v, p));
        // Dual and ping-pong are hard-routed to the two output channels.
        // Width shapes the original Single network only.
        std::array::from_fn(|c| single[c] + self.pair_mix * (paired[c] - single[c]))
    }
}
