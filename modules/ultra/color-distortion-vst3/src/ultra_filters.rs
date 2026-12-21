//! Two shared stereo filter buses. Oscillators select Direct, A or B; the
//! global cable connects neither bus, A -> B, or B -> A. A downstream cable
//! carries the complete bus (including every oscillator feeding that bus).
//!
//! Each physical filter runs once on the sum at its input. There are no
//! duplicated per-oscillator filters and no feedback cycles in this graph.

use std::f32::consts::PI;

const COMB: usize = 4;
const MIN_COMB_FREQUENCY: f32 = 20.0;

#[derive(Clone, Copy, Debug)]
pub struct FilterConfig {
    pub enabled: bool,
    /// 0 low-pass, 1 high-pass, 2 band-pass, 3 notch, 4 comb.
    pub mode: u8,
    pub cutoff: f32,
    /// 0..1, mapped to Q = 0.5..20 or comb feedback = 0.35..0.95.
    pub resonance: f32,
    pub prediction: surprise_dsp::Settings,
}

impl Default for FilterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: 0,
            cutoff: 1000.0,
            resonance: 0.0,
            prediction: Default::default(),
        }
    }
}

fn finite(value: f32, fallback: f32, lo: f32, hi: f32) -> f32 {
    if value.is_finite() {
        value.clamp(lo, hi)
    } else {
        fallback
    }
}

struct CombDelay {
    history: Box<[[f32; 2]]>,
    write: usize,
    valid_frames: usize,
    delay: f32,
    feedback: f32,
}

impl CombDelay {
    fn new(sample_rate: f32) -> Self {
        let capacity = (sample_rate / MIN_COMB_FREQUENCY).ceil() as usize + 2;
        Self {
            history: vec![[0.0; 2]; capacity].into_boxed_slice(),
            write: 0,
            valid_frames: 0,
            delay: 0.0,
            feedback: 0.0,
        }
    }

    fn clear(&mut self) {
        self.write = 0;
        self.valid_frames = 0;
    }

    fn copy_from(&mut self, source: &Self) {
        self.write = source.write;
        self.valid_frames = source.valid_frames;
        self.delay = source.delay;
        self.feedback = source.feedback;
        let tail = source.valid_frames.min(source.write);
        let contiguous = source.write - tail..source.write;
        self.history[contiguous.clone()].copy_from_slice(&source.history[contiguous]);
        let end = self.history.len() - (source.valid_frames - tail);
        self.history[end..].copy_from_slice(&source.history[end..]);
    }

    fn read(&self, samples_back: usize) -> [f32; 2] {
        if samples_back > self.valid_frames {
            return [0.0; 2];
        }
        let capacity = self.history.len();
        let position = self.write + capacity - samples_back;
        self.history[if position < capacity {
            position
        } else {
            position - capacity
        }]
    }

    fn process(
        &mut self,
        input: [f32; 2],
        target_delay: f32,
        target_feedback: f32,
        smooth: f32,
    ) -> [f32; 2] {
        if self.valid_frames == 0 {
            self.delay = target_delay;
            self.feedback = target_feedback;
        } else {
            self.delay += (target_delay - self.delay) * smooth;
            self.feedback += (target_feedback - self.feedback) * smooth;
        }

        let whole = self.delay as usize;
        let fraction = self.delay - whole as f32;
        let near = self.read(whole);
        let far = self.read(whole + 1);
        let output = std::array::from_fn(|i| {
            let dry = if input[i].is_finite() { input[i] } else { 0.0 };
            let delayed = near[i] + (far[i] - near[i]) * fraction;
            // Normalize the input so peak gain is unity, even with strong
            // resonance or two comb filters in series.
            let sample = (1.0 - self.feedback) * dry + self.feedback * delayed;
            if sample.is_finite() && sample.abs() >= 1.0e-20 {
                sample
            } else {
                0.0
            }
        });
        self.history[self.write] = output;
        self.write += 1;
        if self.write == self.history.len() {
            self.write = 0;
        }
        self.valid_frames = (self.valid_frames + 1).min(self.history.len());
        output
    }
}

#[derive(Clone, Copy)]
struct FilterState {
    integrators: [[f32; 2]; 2],
    g: f32,
    k: f32,
    target_g: f32,
    target_k: f32,
    cutoff: f32,
    resonance: f32,
    mode_mix: [f32; 4],
    comb_mix: f32,
    wet: f32,
    tick: u8,
    initialized: bool,
}

impl Default for FilterState {
    fn default() -> Self {
        Self {
            integrators: [[0.0; 2]; 2],
            g: 0.0,
            k: 2.0,
            target_g: 0.0,
            target_k: 2.0,
            cutoff: -1.0,
            resonance: -1.0,
            mode_mix: [1.0, 0.0, 0.0, 0.0],
            comb_mix: 0.0,
            wet: 0.0,
            tick: 0,
            initialized: false,
        }
    }
}

pub struct StereoFilter {
    sample_rate: f32,
    state: FilterState,
    comb: CombDelay,
    smooth: f32,
    step: f32,
}

impl StereoFilter {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = finite(sample_rate, 48000.0, 8000.0, 768000.0);
        Self {
            sample_rate,
            state: FilterState::default(),
            comb: CombDelay::new(sample_rate),
            smooth: 1.0 - (-1.0 / (sample_rate * 0.005)).exp(),
            step: 1.0 / (sample_rate * 0.020),
        }
    }

    pub fn reset(&mut self) {
        self.state = FilterState::default();
        self.comb.clear();
    }

    fn copy_from(&mut self, source: &Self) {
        self.state = source.state;
        self.comb.copy_from(&source.comb);
    }

    pub fn process(&mut self, input: [f32; 2], config: FilterConfig) -> [f32; 2] {
        let state = &mut self.state;
        let mode = usize::from(config.mode).min(COMB);
        let target_comb = f32::from(mode == COMB);
        // Transcendental coefficient work is bounded to one update per 16
        // samples and skipped entirely if the target is unchanged.
        if state.tick == 0 || !state.initialized {
            let minimum = if mode == COMB {
                MIN_COMB_FREQUENCY
            } else {
                10.0
            };
            let cutoff = finite(config.cutoff, 1000.0, minimum, self.sample_rate * 0.45);
            let resonance = finite(config.resonance, 0.0, 0.0, 1.0);
            if cutoff != state.cutoff {
                state.cutoff = cutoff;
                state.target_g = (PI * cutoff / self.sample_rate).tan();
            }
            if resonance != state.resonance {
                state.resonance = resonance;
                state.target_k = (0.5 + 19.5 * resonance * resonance).recip();
            }
        }
        state.tick = (state.tick + 1) & 15;
        let target_wet = if config.enabled { 1.0 } else { 0.0 };
        if !state.initialized {
            state.g = state.target_g;
            state.k = state.target_k;
            state.wet = target_wet;
            state.comb_mix = target_comb;
            if mode != COMB {
                state.mode_mix = std::array::from_fn(|i| if i == mode { 1.0 } else { 0.0 });
            }
            state.initialized = true;
        } else {
            state.g += (state.target_g - state.g) * self.smooth;
            state.k += (state.target_k - state.k) * self.smooth;
            state.wet += (target_wet - state.wet).clamp(-self.step, self.step);
            state.comb_mix += (target_comb - state.comb_mix).clamp(-self.step, self.step);
            if mode != COMB {
                // A common exponential keeps the four weights complementary.
                for (i, weight) in state.mode_mix.iter_mut().enumerate() {
                    *weight += ((if i == mode { 1.0 } else { 0.0 }) - *weight) * self.smooth;
                }
            }
        }
        let comb = if state.comb_mix != 0.0 && state.wet != 0.0 {
            self.comb.process(
                input,
                self.sample_rate / state.cutoff.max(MIN_COMB_FREQUENCY),
                0.35 + 0.60 * state.resonance,
                self.smooth,
            )
        } else {
            if self.comb.valid_frames != 0 {
                self.comb.clear();
            }
            [0.0; 2]
        };
        let a1 = (1.0 + state.g * (state.g + state.k)).recip();
        let a2 = state.g * a1;
        let a3 = state.g * a2;
        std::array::from_fn(|channel| {
            let x = if input[channel].is_finite() {
                input[channel]
            } else {
                0.0
            };
            let [ic1, ic2] = state.integrators[channel];
            let v3 = x - ic2;
            let band = a1 * ic1 + a2 * v3;
            let low = ic2 + a2 * ic1 + a3 * v3;
            let high = x - state.k * band - low;
            let next = [2.0 * band - ic1, 2.0 * low - ic2];
            if next.iter().all(|v| v.is_finite()) {
                // Flush tiny tails explicitly instead of depending on FTZ.
                state.integrators[channel] = next.map(|v| if v.abs() < 1.0e-20 { 0.0 } else { v });
            } else {
                state.integrators[channel] = [0.0; 2];
            }
            let svf = state.mode_mix[0] * low
                + state.mode_mix[1] * high
                + state.mode_mix[2] * band
                + state.mode_mix[3] * (high + low);
            let filtered = if state.comb_mix == 0.0 {
                svf
            } else if state.comb_mix == 1.0 {
                comb[channel]
            } else {
                svf + (comb[channel] - svf) * state.comb_mix
            };
            if state.wet == 0.0 {
                x
            } else {
                let result = x + (filtered - x) * state.wet;
                if result.is_finite() {
                    result
                } else {
                    0.0
                }
            }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Topology<const N: usize> {
    routes: [u8; N],
    order: u8,
}
impl<const N: usize> Topology<N> {
    fn new(routes: [u8; N], order: u8) -> Self {
        Self {
            routes: routes.map(|r| r.min(2)),
            order: order.min(2),
        }
    }
}

struct FilterPair {
    filters: [StereoFilter; 2],
}
impl FilterPair {
    fn new(sample_rate: f32) -> Self {
        Self {
            filters: std::array::from_fn(|_| StereoFilter::new(sample_rate)),
        }
    }
    fn reset(&mut self) {
        for filter in &mut self.filters {
            filter.reset();
        }
    }
    fn copy_from(&mut self, source: &Self) {
        for (filter, previous) in self.filters.iter_mut().zip(&source.filters) {
            filter.copy_from(previous);
        }
    }
    fn process<const N: usize>(
        &mut self,
        signals: [[f32; 2]; N],
        topology: Topology<N>,
        config: [FilterConfig; 2],
    ) -> [f32; 2] {
        let mut buses = [[0.0; 2]; 3];
        for (signal, route) in signals.iter().zip(topology.routes) {
            for (bus, sample) in buses[route as usize].iter_mut().zip(signal) {
                *bus += if sample.is_finite() { *sample } else { 0.0 };
            }
        }
        let filtered = match topology.order {
            1 => {
                let a = self.filters[0].process(buses[1], config[0]);
                let b_input = std::array::from_fn(|i| a[i] + buses[2][i]);
                self.filters[1].process(b_input, config[1])
            }
            2 => {
                let b = self.filters[1].process(buses[2], config[1]);
                let a_input = std::array::from_fn(|i| b[i] + buses[1][i]);
                self.filters[0].process(a_input, config[0])
            }
            _ => {
                let a = self.filters[0].process(buses[1], config[0]);
                let b = self.filters[1].process(buses[2], config[1]);
                std::array::from_fn(|i| a[i] + b[i])
            }
        };
        // Preserve the unfiltered mix bit-for-bit, regardless of regrouping
        // into buses, once both bypass crossfades have reached their endpoint.
        if self.filters.iter().all(|filter| filter.state.wet == 0.0) {
            return std::array::from_fn(|i| {
                signals.iter().fold(0.0, |sum, s| {
                    sum + if s[i].is_finite() { s[i] } else { 0.0 }
                })
            });
        }
        std::array::from_fn(|i| buses[0][i] + filtered[i])
    }
}

/// Allocation-free shared stereo filters, with a 20 ms crossfade when cables
/// change. Rapid cable edits finish the current crossfade before adopting the
/// latest requested graph, keeping the number of running graphs bounded to two.
pub struct FilterRack<const N: usize = 3> {
    active: FilterPair,
    previous: FilterPair,
    previous_topology: Option<Topology<N>>,
    topology: Option<Topology<N>>,
    blend: f32,
    step: f32,
    prediction: surprise_dsp::Rack,
    predictive:bool,
}

impl<const N: usize> FilterRack<N> {
    pub fn new(sample_rate:f32)->Self{Self::with_meters(sample_rate,true,std::array::from_fn(|_|std::sync::Arc::new(surprise_dsp::MeterBus::default())))}
    pub fn with_meters(sample_rate:f32,offline:bool,meters:[std::sync::Arc<surprise_dsp::MeterBus>;2])->Self{Self::with_configuration(sample_rate,offline,surprise_dsp::HOP,meters)}
    pub fn with_configuration(sample_rate:f32,offline:bool,maximum_block:usize,meters:[std::sync::Arc<surprise_dsp::MeterBus>;2])->Self{
        let sample_rate = finite(sample_rate, 48000.0, 8000.0, 768000.0);
        Self {
            prediction:surprise_dsp::Rack::with_maximum_block(sample_rate as f64,offline,maximum_block,meters),
            predictive:false,
            active: FilterPair::new(sample_rate),
            previous: FilterPair::new(sample_rate),
            previous_topology: None,
            topology: None,
            blend: 1.0,
            step: 1.0 / (sample_rate * 0.020),
        }
    }
    pub fn latency_samples_with_windows(&self,kinds:[Option<surprise_dsp::Kind>;2],windows:[surprise_dsp::Window;2],order:u8)->usize{self.prediction.latency_samples_with_windows(kinds,windows,order)}
    pub fn latency_samples(&self,kinds:[Option<surprise_dsp::Kind>;2],order:u8)->usize{self.prediction.latency_samples(kinds,order)}
    pub fn reset(&mut self) {
        self.prediction.clear();self.predictive=false;
        self.active.reset();
        self.previous.reset();
        self.topology = None;
        self.previous_topology = None;
        self.blend = 1.0;
    }

    pub fn reset_prediction(&mut self){self.prediction.clear();}
    /// Most recent parameter targets used to update the active filters' coefficients.
    pub(crate) fn parameter_targets(&self) -> [f32; 4] {
        let [a, b] = &self.active.filters;
        [
            a.state.cutoff,
            a.state.resonance,
            b.state.cutoff,
            b.state.resonance,
        ]
    }

    /// routes: 0 = Direct, 1 = filter bus A, 2 = filter bus B.
    /// order: 0 = unlinked/parallel, 1 = A -> B, 2 = B -> A.
    pub fn process(
        &mut self,
        signals: [[f32; 2]; N],
        routes: [u8; N],
        order: u8,
        config: [FilterConfig; 2],
    ) -> [f32; 2] {
        let selected=config.map(|c|c.mode==5||c.mode==6||c.mode==7||c.mode==8);
        if selected.iter().any(|s|*s){self.predictive=true;let settings=config.map(|c|{let mut p=c.prediction;if !c.enabled{p.bypass();}p});let filters=&mut self.active.filters;return self.prediction.frame(signals,routes,order,selected,settings,|i,x|filters[i].process(x,config[i]));}
        if self.predictive{self.active.reset();self.previous.reset();self.topology=None;self.previous_topology=None;self.prediction.clear();self.predictive=false;}
        let requested = Topology::new(routes, order);
        if self.topology.is_none() {
            self.topology = Some(requested);
        }
        if self.previous_topology.is_none() && self.topology != Some(requested) {
            self.previous.copy_from(&self.active);
            self.previous_topology = self.topology;
            self.topology = Some(requested);
            self.blend = 0.0;
        }
        let current = self.active.process(signals, self.topology.unwrap(), config);
        if let Some(old_topology) = self.previous_topology {
            let old = self.previous.process(signals, old_topology, config);
            self.blend = (self.blend + self.step).min(1.0);
            let result = std::array::from_fn(|i| old[i] + (current[i] - old[i]) * self.blend);
            if self.blend == 1.0 {
                self.previous_topology = None;
            }
            result
        } else {
            current
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(mode: u8, cutoff: f32) -> FilterConfig {
        FilterConfig {
            enabled: true,
            mode,
            cutoff,
            resonance: 0.0,
            prediction:Default::default(),
        }
    }
    fn rms(mode: u8, frequency: f32) -> f32 {
        let mut rack = FilterRack::new(48000.0);
        let mut power = 0.0;
        for n in 0..48000 {
            let x = (2.0 * PI * frequency * n as f32 / 48000.0).sin() * 0.1;
            let y = rack.process(
                [[x; 2], [0.0; 2], [0.0; 2]],
                [1, 0, 0],
                0,
                [enabled(mode, 1000.0), FilterConfig::default()],
            );
            if n >= 24000 {
                power += y[0] * y[0];
            }
        }
        (power / 24000.0).sqrt()
    }

    #[test]
    fn disabled_filters_are_exact_identity_for_every_graph() {
        for routes in [[0, 0, 0], [1, 1, 2], [2, 1, 2], [2, 2, 2]] {
            for order in 0..3 {
                let mut rack = FilterRack::new(48000.0);
                for signals in [
                    [[0.1, 0.2], [0.7, -0.1], [-0.5, 0.4]],
                    [[1e-12, 0.3], [0.1, 0.7], [0.4, -0.8]],
                ] {
                    let result = rack.process(signals, routes, order, [FilterConfig::default(); 2]);
                    assert_eq!(
                        result,
                        std::array::from_fn(|i| signals.iter().fold(0.0, |s, v| s + v[i]))
                    );
                }
            }
        }
    }

    #[test]
    fn direct_signal_does_not_enter_either_filter() {
        let mut rack = FilterRack::new(48000.0);
        let config = [enabled(0, 20.0), enabled(1, 20000.0)];
        for order in 0..3 {
            let result = rack.process([[0.3, -0.4], [0.0; 2], [0.0; 2]], [0; 3], order, config);
            assert_eq!(result, [0.3, -0.4]);
        }
    }

    #[test]
    fn shared_bus_is_summed_before_a_single_filter() {
        let config = [enabled(0, 1600.0), enabled(1, 400.0)];
        for route in 1..3 {
            let mut shared = FilterRack::new(48000.0);
            let mut summed = FilterRack::new(48000.0);
            for n in 0..5000 {
                let a = (n as f32 * 0.1).sin() * 0.1;
                let b = (n as f32 * 0.23).cos() * 0.3;
                let actual =
                    shared.process([[a; 2], [b; 2], [0.0; 2]], [route, route, 0], 0, config);
                let expected =
                    summed.process([[a + b; 2], [0.0; 2], [0.0; 2]], [route, 0, 0], 0, config);
                assert_eq!(actual, expected);
            }
        }
    }

    #[test]
    fn serial_cable_carries_entire_upstream_bus_to_downstream_input() {
        for order in 1..3 {
            let config = [enabled(0, 1000.0), enabled(1, 300.0)];
            let mut rack = FilterRack::new(48000.0);
            let mut a = StereoFilter::new(48000.0);
            let mut b = StereoFilter::new(48000.0);
            for n in 0..4000 {
                let signals = [
                    [0.03; 2],
                    [(n as f32 * 0.08).sin() * 0.2; 2],
                    [(n as f32 * 0.15).cos() * 0.1; 2],
                ];
                let actual = rack.process(signals, [0, 1, 2], order, config);
                let expected = if order == 1 {
                    let y = a.process(signals[1], config[0]);
                    b.process(std::array::from_fn(|i| y[i] + signals[2][i]), config[1])
                } else {
                    let y = b.process(signals[2], config[1]);
                    a.process(std::array::from_fn(|i| y[i] + signals[1][i]), config[0])
                };
                assert_eq!(actual, expected.map(|x| x + 0.03));
            }
        }
    }

    #[test]
    fn lowpass_and_highpass_have_expected_rejection() {
        assert!(rms(0, 100.0) > rms(0, 8000.0) * 30.0);
        assert!(rms(1, 8000.0) > rms(1, 100.0) * 30.0);
    }

    #[test]
    fn serial_order_changes_differently_routed_sources() {
        let mut forward = FilterRack::new(48000.0);
        let mut reverse = FilterRack::new(48000.0);
        let config = [enabled(0, 1500.0), enabled(1, 800.0)];
        let mut delta = 0.0;
        for n in 0..5000 {
            let x = (n as f32 * 0.1).sin() * 0.1;
            let signals = [[x; 2], [x; 2], [0.0; 2]];
            let a = forward.process(signals, [1, 2, 0], 1, config);
            let b = reverse.process(signals, [1, 2, 0], 2, config);
            delta += (a[0] - b[0]).abs();
        }
        assert!(delta > 10.0);
    }

    #[test]
    fn comb_echoes_at_cutoff_period_and_keeps_stereo_channels_independent() {
        let mut filter = StereoFilter::new(48000.0);
        let config = FilterConfig {
            resonance: 0.5,
            ..enabled(COMB as u8, 1000.0)
        };
        let feedback = 0.35 + 0.60 * config.resonance;
        for sample in 0..145 {
            let signal = [f32::from(sample == 0), 0.0];
            let output = filter.process(signal, config);
            let expected = if sample % 48 == 0 {
                (1.0 - feedback) * feedback.powi(sample / 48)
            } else {
                0.0
            };
            assert!((output[0] - expected).abs() < 1.0e-6, "sample {sample}");
            assert_eq!(output[1], 0.0);
        }
    }

    #[test]
    fn comb_preserves_fractional_history_during_rerouting_and_clears_on_reset() {
        let cutoff = 48000.0 / 48.5;
        let config = [enabled(COMB as u8, cutoff), FilterConfig::default()];
        let mut rerouted = FilterRack::<1>::new(48000.0);
        let mut reference = FilterRack::<1>::new(48000.0);
        // Warm up far enough to wrap both rings before the fractional echo.
        for _ in 0..2450 {
            rerouted.process([[0.0; 2]], [1], 0, config);
            reference.process([[0.0; 2]], [1], 0, config);
        }
        for sample in 0..80 {
            let input = [[f32::from(sample == 0), 0.0]];
            let order = u8::from(sample >= 32);
            let actual = rerouted.process(input, [1], order, config);
            assert_eq!(actual, reference.process(input, [1], 0, config));
            if matches!(sample, 48 | 49) {
                assert!((actual[0] - 0.65 * 0.35 * 0.5).abs() < 1.0e-6);
            }
        }
        rerouted.reset();
        for _ in 0..100 {
            assert_eq!(rerouted.process([[0.0; 2]], [1], 1, config), [0.0; 2]);
        }
    }

    #[test]
    fn cutoff_resonance_mode_bypass_and_topology_automation_remain_finite() {
        for sample_rate in [8000.0, 44100.0, 48000.0, 96000.0, 768000.0] {
            let mut rack = FilterRack::new(sample_rate);
            let mut maximum = 0.0_f32;
            for n in 0..60000 {
                let high = (n / 901) % 2 == 0;
                let config = [
                    FilterConfig {
                        enabled: (n / 601) % 2 == 0,
                        mode: ((n / 499) % 5) as u8,
                        cutoff: if high { sample_rate * 0.45 } else { 10.0 },
                        resonance: 1.0,
                        prediction: Default::default(),
                    },
                    FilterConfig {
                        enabled: true,
                        mode: ((n / 701) % 5) as u8,
                        cutoff: 1100.0,
                        resonance: 1.0,
                        prediction: Default::default(),
                    },
                ];
                let x = ((n as f32) * 0.33).sin() * 0.03;
                let y = rack.process(
                    [[x; 2], [-x * 0.8; 2], [x * 0.3; 2]],
                    [((n / 300) % 3) as u8, 1, 2],
                    ((n / 1000) % 3) as u8,
                    config,
                );
                assert!(
                    y.iter().all(|s| s.is_finite()),
                    "{sample_rate} Hz at frame {n}"
                );
                maximum = maximum.max(y[0].abs());
            }
            assert!(
                maximum < 20.0,
                "Unexpectedly unstable response {maximum} at {sample_rate}"
            );
            rack.reset();
            assert_eq!(
                rack.process([[0.0; 2]; 3], [0; 3], 0, [FilterConfig::default(); 2]),
                [0.0; 2]
            );
        }
    }
}
