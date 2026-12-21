#[derive(Clone)]
pub struct Delay {
    data: Vec<f64>,
    cursor: usize,
}
impl Delay {
    pub fn new(frames: usize) -> Self {
        Self {
            data: vec![0.; frames + 4],
            cursor: 0,
        }
    }
    pub fn push(&mut self, x: f64) {
        self.data[self.cursor] = x;
        self.cursor = (self.cursor + 1) % self.data.len();
    }
    pub fn read(&self, delay: f64) -> f64 {
        let len = self.data.len();
        let pos =
            (self.cursor as f64 - 1. - delay.clamp(1., (len - 3) as f64)).rem_euclid(len as f64);
        let i = pos.floor() as usize;
        let t = pos - i as f64;
        let a = self.data[(i + len - 1) % len];
        let b = self.data[i];
        let c = self.data[(i + 1) % len];
        let d = self.data[(i + 2) % len];
        b + 0.5 * t * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
    }
    pub fn reset(&mut self) {
        self.data.fill(0.);
        self.cursor = 0;
    }
}
