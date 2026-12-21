//! K-weighted stereo energy measurement for transformer gain matching.
//! This is a weighting filter, not a gated/integrated LUFS meter.
//! Coefficients follow the published BS.1770 shelf/RLB parameterization.
#[derive(Clone)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}
impl Biquad {
    fn frame(&mut self, input: [f64; 2]) -> [f64; 2] {
        std::array::from_fn(|ch| {
            let y = self.b[0] * input[ch] + self.z[ch][0];
            self.z[ch][0] = self.b[1] * input[ch] - self.a[0] * y + self.z[ch][1];
            self.z[ch][1] = self.b[2] * input[ch] - self.a[1] * y;
            for z in &mut self.z[ch] {
                if z.abs() < 1e-25 {
                    *z = 0.;
                }
            }
            y
        })
    }
}
pub(crate) struct KWeight {
    shelf: Biquad,
    highpass: Biquad,
}
impl KWeight {
    pub(crate) fn new(rate: f32) -> Self {
        let fs = if rate.is_finite() {
            rate.clamp(8000., 768000.) as f64
        } else {
            48000.
        };
        let k = (std::f64::consts::PI * 1681.974450955533 / fs).tan();
        let q = 0.7071752369554196;
        let high = 10_f64.powf(3.999843853973347 / 20.);
        let middle = high.powf(0.4996667741545416);
        let d = 1. + k / q + k * k;
        let shelf = Biquad {
            b: [
                (high + middle * k / q + k * k) / d,
                2. * (k * k - high) / d,
                (high - middle * k / q + k * k) / d,
            ],
            a: [2. * (k * k - 1.) / d, (1. - k / q + k * k) / d],
            z: [[0.; 2]; 2],
        };
        let k = (std::f64::consts::PI * 38.13547087602444 / fs).tan();
        let q = 0.5003270373238773;
        let d = 1. + k / q + k * k;
        let highpass = Biquad {
            b: [1., -2., 1.],
            a: [2. * (k * k - 1.) / d, (1. - k / q + k * k) / d],
            z: [[0.; 2]; 2],
        };
        Self { shelf, highpass }
    }
    pub(crate) fn reset(&mut self) {
        self.shelf.z = [[0.; 2]; 2];
        self.highpass.z = [[0.; 2]; 2];
    }
    pub(crate) fn frame(&mut self, input: [f32; 2]) -> [f64; 2] {
        self.highpass.frame(
            self.shelf
                .frame(input.map(|x| if x.is_finite() { x as f64 } else { 0. })),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_48k_coefficients_stereo_and_reset() {
        let mut f = KWeight::new(48000.);
        for (got, want) in
            f.shelf
                .b
                .into_iter()
                .zip([1.53512485958697, -2.69169618940638, 1.19839281085285])
        {
            assert!((got - want).abs() < 1e-12);
        }
        for i in 0..96000 {
            let x = (i as f32 * 0.13).sin();
            let y = f.frame([x, -x]);
            assert_eq!(y[0], -y[1]);
        }
        f.reset();
        assert_eq!(f.frame([0.; 2]), [0.; 2]);
    }
}
