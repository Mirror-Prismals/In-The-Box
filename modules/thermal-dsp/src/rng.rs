struct Rng {
    state: [u32; 624],
    index: usize,
    cached: Option<f64>,
}
impl Rng {
    fn new(seed: u32) -> Self {
        let mut state = [0u32; 624];
        state[0] = seed;
        for i in 1..624 {
            state[i] = 1812433253u32
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self {
            state,
            index: 624,
            cached: None,
        }
    }

    fn word(&mut self) -> u32 {
        if self.index >= 624 {
            for i in 0..624 {
                let x = (self.state[i] & 0x80000000) | (self.state[(i + 1) % 624] & 0x7fffffff);
                self.state[i] = self.state[(i + 397) % 624]
                    ^ (x >> 1)
                    ^ if x & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut x = self.state[self.index];
        self.index += 1;
        x ^= x >> 11;
        x ^= (x << 7) & 0x9d2c5680;
        x ^= (x << 15) & 0xefc60000;
        x ^= x >> 18;
        x
    }
    fn uniform(&mut self) -> f64 {
        let a = (self.word() >> 5) as f64;
        let b = (self.word() >> 6) as f64;
        (a * 67108864. + b) / 9007199254740992.
    }
    fn normal(&mut self) -> f64 {
        if let Some(v) = self.cached.take() {
            return v;
        }
        loop {
            let a = 2. * self.uniform() - 1.;
            let b = 2. * self.uniform() - 1.;
            let r = a * a + b * b;
            if r > 0. && r < 1. {
                let f = (-2. * r.ln() / r).sqrt();
                self.cached = Some(a * f);
                return b * f;
            }
        }
    }
}