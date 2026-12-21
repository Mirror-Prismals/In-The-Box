/*
 * Copyright (C) 2011 Google Inc. All rights reserved.
 *
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions
 * are met:
 *
 * 1.  Redistributions of source code must retain the above copyright
 *     notice, this list of conditions and the following disclaimer.
 * 2.  Redistributions in binary form must reproduce the above copyright
 *     notice, this list of conditions and the following disclaimer in the
 *     documentation and/or other materials provided with the distribution.
 * 3.  Neither the name of Apple Inc. ("Apple") nor the names of
 *     its contributors may be used to endorse or promote products derived
 *     from this software without specific prior written permission.
 *
 * THIS SOFTWARE IS PROVIDED BY APPLE AND ITS CONTRIBUTORS "AS IS" AND ANY
 * EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
 * WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
 * DISCLAIMED. IN NO EVENT SHALL APPLE OR ITS CONTRIBUTORS BE LIABLE FOR ANY
 * DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
 * (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
 * LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND
 * ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
 * (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF
 * THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
 */

// Sample-clock translation of WebKit's 32-frame compressor kernel.
// Fixed Quadrature settings: threshold -5 dB, knee 4 dB, ratio 12, attack
// 3 ms, release 120 ms, and the original 6 ms look-ahead / makeup gain.
fn db(x: f32) -> f32 {
    20. * x.log10()
}
fn linear(x: f32) -> f32 {
    10f32.powf(x / 20.)
}
pub struct Compressor {
    sr: f32,
    k: f32,
    threshold: f32,
    knee: f32,
    yknee: f32,
    master: f32,
    detector: f32,
    gain: f32,
    max_diff: f32,
    desired: f32,
    rate: f32,
    frame: usize,
    delay: [[f32; 1024]; 2],
    read: usize,
    write: usize,
}
impl Compressor {
    pub fn new(sr: f64) -> Self {
        let sr = sr as f32;
        let mut c = Self {
            sr,
            k: 5.,
            threshold: linear(-5.),
            knee: linear(-1.),
            yknee: 0.,
            master: 1.,
            detector: 0.,
            gain: 1.,
            max_diff: -1.,
            desired: 0.,
            rate: 0.,
            frame: 0,
            delay: [[0.; 1024]; 2],
            read: 0,
            write: (0.006 * sr) as usize,
        };
        c.write = c.write.min(1023);
        let mut min = 0.1;
        let mut max = 10000.;
        for _ in 0..15 {
            let x = c.knee;
            let slope = (db(c.curve(x * 1.001)) - db(c.curve(x))) / (db(x * 1.001) - db(x));
            if slope < 1. / 12. {
                max = c.k;
            } else {
                min = c.k;
            }
            c.k = (min * max).sqrt();
        }
        c.yknee = db(c.curve(c.knee));
        c.master = (1. / c.saturate(1.)).powf(0.6);
        c
    }
    fn curve(&self, x: f32) -> f32 {
        if x < self.threshold {
            x
        } else {
            self.threshold + (1. - (-self.k * (x - self.threshold)).exp()) / self.k
        }
    }
    fn saturate(&self, x: f32) -> f32 {
        if x < self.knee {
            self.curve(x)
        } else {
            linear(self.yknee + (db(x) + 1.) / 12.)
        }
    }
    pub fn reset(&mut self) {
        self.detector = 0.;
        self.gain = 1.;
        self.max_diff = -1.;
        self.frame = 0;
        self.delay = [[0.; 1024]; 2];
        self.read = 0;
        self.write = ((0.006 * self.sr) as usize).min(1023);
    }
    pub fn sample(&mut self, input: [f64; 2]) -> [f64; 2] {
        if self.frame % 32 == 0 {
            self.desired = self.detector.clamp(0., 1.).asin() / std::f32::consts::FRAC_PI_2;
            let releasing = self.desired > self.gain;
            let mut diff = db(self.gain / self.desired);
            if !diff.is_finite() {
                diff = if releasing { -1. } else { 1. };
            }
            if releasing {
                self.max_diff = -1.;
                let x = 0.25 * (diff.clamp(-12., 0.) + 12.);
                let [y1, y2, y3, y4] = [0.09, 0.16, 0.42, 0.98].map(|v| self.sr * 0.12 * v);
                let a = y1;
                let b = -1.578832 * y1 + 2.3305838 * y2 - 0.9141194 * y3 + 0.16236775 * y4;
                let c = 0.5334143 * y1 - 1.2727368 * y2 + 0.9258856 * y3 - 0.1865631 * y4;
                let d = 0.08783463 * y1 - 0.1694163 * y2 + 0.08588058 * y3 - 0.004298914 * y4;
                let e = -0.042416882 * y1 + 0.11156938 * y2 - 0.097646765 * y3 + 0.028494263 * y4;
                self.rate =
                    linear(5. / (a + b * x + c * x * x + d * x * x * x + e * x * x * x * x));
            } else {
                self.max_diff = self.max_diff.max(diff);
                self.rate = 1. - (0.25 / self.max_diff.max(0.5)).powf(1. / (self.sr * 0.003));
            }
        }
        let input = input.map(|v| v as f32);
        let peak = input[0].abs().max(input[1].abs());
        for ch in 0..2 {
            self.delay[ch][self.write] = input[ch];
        }
        let attenuation = if peak <= 0.0001 {
            1.
        } else {
            self.saturate(peak) / peak
        };
        let release = linear((-db(attenuation)).max(2.) / (self.sr * 0.0025)) - 1.;
        self.detector += (attenuation - self.detector)
            * if attenuation > self.detector {
                release
            } else {
                1.
            };
        self.detector = self.detector.min(1.);
        if !self.detector.is_finite() {
            self.detector = 1.;
        }
        if self.rate < 1. {
            self.gain += (self.desired - self.gain) * self.rate;
        } else {
            self.gain = (self.gain * self.rate).min(1.);
        }
        let gain = self.master * (std::f32::consts::FRAC_PI_2 * self.gain).sin();
        let out = std::array::from_fn(|ch| (self.delay[ch][self.read] * gain) as f64);
        self.read = (self.read + 1) & 1023;
        self.write = (self.write + 1) & 1023;
        self.frame += 1;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_webkit_offline_audio() {
        let data: serde_json::Value = serde_json::from_str(include_str!(
            "../../reference/quadrature/compressor_webkit.json"
        ))
        .unwrap();
        let mut c = Compressor::new(48000.);
        let mut error = 0f64;
        for i in 0..48000 {
            let x = std::array::from_fn(|ch| {
                let amplitude = if i < 16000 {
                    1.
                } else if i < 32000 {
                    0.1
                } else {
                    0.8
                };
                (0.8 * (std::f64::consts::TAU * (if ch == 0 { 220. } else { 330. }) * i as f64
                    / 48000.)
                    .sin()
                    * amplitude) as f32 as f64
            });
            let y = c.sample(x);
            if i % 32 == 0 {
                for ch in 0..2 {
                    let expected = data[if ch == 0 { "left" } else { "right" }][i / 32]
                        .as_f64()
                        .unwrap();
                    error = error.max((expected - y[ch]).abs());
                }
            }
        }
        assert!(error < 0.00002, "WebKit compressor max error {error}");
    }
}
