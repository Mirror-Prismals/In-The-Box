//! Ultra composition layer. The original colour algorithms remain in their own processors.
use crate::{
    circuit, circuit_params,
    ultra_filters::{FilterConfig, FilterRack},
    ultra_modulation::{EnvelopeConfig, LfoConfig, Modulator},
    ultra_params::*,
    *,
};

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct EngineMod {
    pub offsets: [f32; 7],
    pub fm_hz: f32,
    pub bend_offsets: [f32; 2],
    pub pitch_scale: Option<f64>,
    pub external_voice_amp: bool,
    pub stepped_pitch: bool,
}
impl EngineMod {
    pub fn apply(self, a: &mut ifs_dsp::Params, b: &mut su3::Params, cnot: &mut f32) {
        // The zero-modulation path performs no extra arithmetic on the original parameters.
        if self.offsets[0] != 0.0 || self.fm_hz != 0.0 {
            let ratio = 2.0_f64.powf(self.offsets[0] as f64 * 8.0);
            a.rate = (a.rate * ratio + self.fm_hz as f64).clamp(2.0, 4000.0);
            // SU(3) applies audio-rate FM after its manual rate smoother.
            b.rate = (b.rate * ratio).clamp(2.0, 2000.0);
        }
        if self.offsets[1] != 0.0 {
            a.feedback = (a.feedback + self.offsets[1] as f64).clamp(0., 1.);
            b.feedback = (b.feedback + self.offsets[1] as f64).clamp(0., 1.);
        }
        if self.offsets[2] != 0.0 {
            *cnot = (*cnot + self.offsets[2]).clamp(0., 1.);
            b.mix = (b.mix + self.offsets[2] as f64).clamp(0., 1.);
        }
        if self.offsets[3] != 0.0 {
            b.twist = (b.twist + self.offsets[3] as f64 * 2.).clamp(-1., 1.);
        }
        if self.offsets[4] != 0.0 {
            b.drive = (b.drive + self.offsets[4] as f64).clamp(0., 1.);
        }
        if self.offsets[5] != 0.0 {
            a.wet = (a.wet + self.offsets[5] as f64).clamp(0., 1.);
            b.wet = (b.wet + self.offsets[5] as f64).clamp(0., 1.);
        }
        if self.offsets[6] != 0.0 {
            a.gain = (a.gain + self.offsets[6] as f64 * 0.35).clamp(0., 0.35);
            b.level = (b.level + self.offsets[6] as f64 * 0.3).clamp(0., 0.3);
        }
    }
}

struct Lane {
    free: ColorEngine,
    midi: midi::MidiEngine,
    gate_mix: f32,
    enabled_gain: f32,
    tap: [f32; 2],
}
impl Lane {
    fn head_colors(&self, c: &OscillatorControls) -> [f32; 6] {
        if !c.enabled.value() { return [0.; 6]; }
        let snapshot = if c.trigger.value() == 0 {
            Some(self.free.peek_snapshot())
        } else {
            self.midi.peek_snapshot()
        };
        snapshot.map_or([0.; 6], |snapshot| snapshot.colors.map(|value| {
            if value.is_finite() { value.clamp(0., 1.) as f32 } else { 0. }
        }))
    }

    fn new(sr: f32, c: &OscillatorControls) -> Self {
        let mut midi = midi::MidiEngine::new(sr, &c.engine);
        midi.locked = c.trigger.value() == 2;
        Self {
            free: ColorEngine::new(sr, &c.engine),
            midi,
            gate_mix: if c.trigger.value() == 0 { 0. } else { 1. },
            enabled_gain: if c.enabled.value() { 1. } else { 0. },
            tap: [0.; 2],
        }
    }
    fn reset(&mut self, c: &OscillatorControls) {
        self.free.reset(&c.engine);
        self.free.modulation = EngineMod::default();
        self.midi.reset(&c.engine);
        self.midi.locked = c.trigger.value() == 2;
        self.gate_mix = if c.trigger.value() == 0 { 0. } else { 1. };
        self.enabled_gain = if c.enabled.value() { 1. } else { 0. };
        self.tap = [0.; 2];
    }
    fn handle(&mut self, event: NoteEvent<()>, c: &OscillatorControls) {
        self.midi.locked = c.trigger.value() == 2;
        self.midi.handle(event, &c.engine);
    }
    fn frame(
        &mut self,
        input: [f32; 2],
        c: &OscillatorControls,
        settings: &EngineSettings,
        m: EngineMod,
        output_routing: Option<midi::VoiceOutputMod<'_>>,
        step: f32,
    ) {
        self.midi.locked = c.trigger.value() == 2;
        self.enabled_gain +=
            ((if c.enabled.value() { 1. } else { 0. }) - self.enabled_gain).clamp(-step, step);
        if self.enabled_gain == 0. {
            self.tap = [0.; 2];
            return;
        }
        self.free.modulation = m;
        let target = if c.trigger.value() == 0 { 0. } else { 1. };
        self.gate_mix += (target - self.gate_mix).clamp(-step, step);
        let free = if self.gate_mix < 1. {
            self.free.frame_prepared(input[0], input[1], settings, None)
        } else {
            [0.; 2]
        };
        let gated = if self.gate_mix > 0. {
            self.midi
                .frame_prepared(input[0], input[1], &c.engine, settings, m, output_routing)
        } else {
            [0.; 2]
        };
        self.tap = std::array::from_fn(|i| {
            (free[i] * (1. - self.gate_mix) + gated[i] * self.gate_mix) * self.enabled_gain
        });
    }
}
pub(crate) struct LfoDisplay {
    pub phase: AtomicU32,
    pub hz: AtomicU32,
    pub history: [AtomicU32; ultra_modulation::HOLD_STEPS],
}

impl LfoDisplay {
    fn clear(&self) {
        self.phase.store(0, Ordering::Relaxed);
        self.hz.store(0, Ordering::Relaxed);
        for value in &self.history {
            value.store(0, Ordering::Relaxed);
        }
    }
}

pub struct UltraDisplay {
    pub(crate) lfos: [LfoDisplay; 4],
    pub(crate) engines: [Arc<DisplayState>; 3],
    offsets: [AtomicU32; SPECTRAL_END],
    ring_values: [[AtomicU32; 2]; 3],
    pub(crate) sources: [AtomicU32; LOCAL_SOURCE_COUNT],
    pub(crate) circuit_values: [[AtomicU32;circuit::WIDTH];2],
    pub(crate) circuit_trace: [[[AtomicU32; 2]; crate::ultra_filters::TRACE_LEN]; 2],
    pub(crate) filter_values: [AtomicU32; 4],
    pub(crate) filter_wet: [AtomicU32; 2],
    pub(crate) fm_depths: [AtomicU32; 6],
    pub(crate) wave_fm_values: [[AtomicU32; 2]; 3],
    pub(crate) pitch: AtomicU32,
    pub(crate) confidence: AtomicU32,
}
impl Default for UltraDisplay {
    fn default() -> Self {
        Self {
            lfos: std::array::from_fn(|_| LfoDisplay {
                phase: AtomicU32::new(0),
                hz: AtomicU32::new(0),
                history: std::array::from_fn(|_| AtomicU32::new(0)),
            }),
            engines: std::array::from_fn(|_| Arc::new(DisplayState::default())),
            offsets: std::array::from_fn(|_| AtomicU32::new(0)),
            ring_values: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits()))),
            sources: std::array::from_fn(|_| AtomicU32::new(0)),
            circuit_values: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits()))),
            circuit_trace: std::array::from_fn(|_| {
                std::array::from_fn(|_| [AtomicU32::new(0), AtomicU32::new(0)])
            }),
            filter_values: std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits())),
            filter_wet: std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits())),
            wave_fm_values: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits()))),
            fm_depths: std::array::from_fn(|_| AtomicU32::new(f32::NAN.to_bits())),
            pitch: AtomicU32::new(0),
            confidence: AtomicU32::new(0),
        }
    }
}
impl UltraDisplay {
    pub(crate) fn set_sample_rate(&self, sample_rate: f32) {
        for display in &self.engines {
            display
                .sample_rate
                .store(sample_rate as u32, Ordering::Relaxed);
        }
    }

    pub(crate) fn live_offset(&self, target: usize) -> Option<f32> {
        let offset = f32::from_bits(self.offsets[target].load(Ordering::Relaxed));
        (offset != 0.0 && offset.is_finite()).then_some(offset)
    }

    pub(crate) fn live_value(&self, target: usize, param: &FloatParam) -> Option<f32> {
        self.live_offset(target).map(|offset| modulated_knob(param, offset))
    }

    pub(crate) fn ring_value(&self, lane: usize, index: usize) -> Option<f32> {
        let value = f32::from_bits(self.ring_values[lane][index].load(Ordering::Relaxed));
        value.is_finite().then_some(value)
    }

    pub(crate) fn clear_modulated_knobs(&self) {
        for lfo in &self.lfos {
            lfo.clear();
        }
        for sample in self.circuit_trace.iter().flatten().flatten() {
            sample.store(0, Ordering::Relaxed);
        }
        for offset in &self.offsets {
            offset.store(0, Ordering::Relaxed);
        }
        for value in self.ring_values.iter().chain(&self.wave_fm_values).flatten() {
            value.store(f32::NAN.to_bits(), Ordering::Relaxed);
        }
        for v in self.circuit_values.iter().flatten(){v.store(f32::NAN.to_bits(),Ordering::Relaxed);}
        for value in &self.filter_wet {
            value.store(f32::NAN.to_bits(), Ordering::Relaxed);
        }
        self.set_modulated_knobs([f32::NAN; 4], [f32::NAN; 6]);
        for engine in &self.engines {
            engine.effective_feedback.store(f32::NAN.to_bits(), Ordering::Relaxed);
            engine.effective_pitch.store(f32::NAN.to_bits(), Ordering::Relaxed);
            engine.effective_output.store(f32::NAN.to_bits(), Ordering::Relaxed);
        }
    }

    fn set_modulated_knobs(&self, filters: [f32; 4], fm: [f32; 6]) {
        for (display, value) in self
            .filter_values
            .iter()
            .chain(&self.fm_depths)
            .zip(filters.into_iter().chain(fm))
        {
            display.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    pub(crate) fn filter_mix(&self, bank: usize) -> Option<f32> {
        let value = f32::from_bits(self.filter_wet[bank].load(Ordering::Relaxed));
        value.is_finite().then_some(value)
    }

    pub(crate) fn filter_value(&self, filter: usize, parameter: usize) -> Option<f32> {
        let value =
            f32::from_bits(self.filter_values[filter * 2 + parameter].load(Ordering::Relaxed));
        value.is_finite().then_some(value)
    }
}
#[derive(Clone, Copy, Default)]
struct ActiveRoute {
    source: usize,
    target: usize,
    depth: f32,
}

pub(crate) struct RenderSettings {
    motion: surprise_controls::motion::Config,
    engines: [EngineSettings; 3],
    envelopes: [EnvelopeConfig; 4],
    lfos: [LfoConfig; 4],
    routes: [ActiveRoute; MODULATION_ROUTE_COUNT],
    route_count: usize,
    modulates_sources: bool,
    output_depths: [[f32; 4]; 3],
}

// Feed 0 is the existing signal, 1 the raw stereo host, then the ten
// generated signals. Read the actual per-sample values, never the UI meters.
fn feed_sample(feed: usize, host: [f32; 2], sources: &[f32; LOCAL_SOURCE_COUNT]) -> [f32; 2] {
    match feed {
        1 => host,
        2..=9 => [sources[feed - 2]; 2],
        10..=11 => [sources[38 + feed - 10]; 2],
        _ => [0.; 2],
    }
}

// A cable change fades the routing gains, never the waveform itself.
#[derive(Clone, Copy, Default)]
struct FeedSwitch { current: usize, previous: usize, mix: f32, initialized: bool }
impl FeedSwitch {
    fn frame(&mut self, next: usize, step: f32, host: [f32;2], sources: &[f32; LOCAL_SOURCE_COUNT]) -> (f32, [f32;2]) {
        if !self.initialized {
            *self = Self { current:next, previous:next, mix:1., initialized:true };
        } else if self.current != next && self.mix >= 1. {
            self.previous = self.current;
            self.current = next;
            self.mix = 0.;
        }
        let sample = feed_sample(self.current,host,sources);
        let original = if self.current == 0 { 1. } else { 0. };
        if self.mix >= 1. { return (original,sample); }
        self.mix = (self.mix + step).min(1.);
        let old = feed_sample(self.previous,host,sources);
        let a = 1. - self.mix;
        (original*self.mix + if self.previous == 0 { a } else { 0. },
         std::array::from_fn(|ch| sample[ch]*self.mix + old[ch]*a))
    }
}

/// A private sine or a shared LFO drives the circuit rate in Hz.
struct WaveFm {
    source: i32,
    previous: i32,
    source_mix: f32,
    phase: f64,
    rate: f64,
    amount: f32,
    routed: [bool; 2],
}

impl WaveFm {
    fn new(o: &OscillatorControls) -> Self {
        let source = o.fm_source.value();
        Self {
            source, previous: source, source_mix: 1., phase: 0.,
            rate: f64::from(o.fm_rate.value()), amount: 0., routed: [false; 2],
        }
    }

    fn frame(
        &mut self, o: &OscillatorControls, offsets: [f32; 2], lfos: &[f32],
        sr: f32, smooth: f32, step: f32,
    ) -> f32 {
        let source = o.fm_source.value();
        if source != self.source && self.source_mix == 1. {
            self.previous = self.source;
            self.source = source;
            self.source_mix = 0.;
        }
        self.source_mix = (self.source_mix + step).min(1.);
        self.routed = offsets.map(|value| value != 0.);
        let amount = if o.uses_fm_amount() {
            modulated_knob(&o.fm_amount, offsets[0])
        } else {
            0.
        };
        self.amount += (amount - self.amount) * smooth;
        let rate = f64::from(modulated_knob(&o.fm_rate, offsets[1]));
        self.rate += (rate - self.rate) * f64::from(smooth);
        let phase = self.phase;
        let hz = self.rate.min(f64::from(ultra_modulation::max_modulator_hz(sr)));
        self.phase = (phase + hz / f64::from(sr)).fract();
        if self.amount == 0. {
            return 0.;
        }
        let wave = |source| {
            if source >= FM_LFO_START {
                lfos[(source - FM_LFO_START) as usize]
            } else {
                (std::f64::consts::TAU * phase).sin() as f32
            }
        };
        let current = wave(self.source);
        let sample = if self.source_mix == 1. {
            current
        } else {
            wave(self.previous) * (1. - self.source_mix) + current * self.source_mix
        };
        self.amount * sample
    }
}

/// One ring insert per oscillator. The sine only multiplies the input;
/// it has no mixer output of its own.
struct RingMod {
    source: RingSource,
    previous: RingSource,
    source_mix: f32,
    mix: f32,
    phase: f64,
    rate: f64,
}

impl RingMod {
    fn new(lane: usize, controls: &OscillatorControls) -> Self {
        let source = controls.ring_source_for(lane);
        Self {
            source,
            previous: source,
            source_mix: 1.0,
            mix: controls.effective_ring_amount(0.0),
            phase: 0.0,
            rate: f64::from(controls.ring_rate.value()),
        }
    }

    fn frame(
        &mut self,
        lane: usize,
        raw: &[[f32; 2]; 3],
        lfos: &[f32],
        controls: &OscillatorControls,
        offsets: [f32; 2],
        sample_rate: f32,
        step: f32,
    ) -> [f32; 2] {
        let source = controls.ring_source_for(lane);
        if source != self.source && self.source_mix == 1.0 {
            self.previous = self.source;
            self.source = source;
            self.source_mix = 0.0;
        }
        self.source_mix = (self.source_mix + step).min(1.0);
        self.mix += (controls.effective_ring_amount(offsets[0]) - self.mix).clamp(-step, step);

        // Keep phase continuous across bypass and source changes. Smooth rate
        // automation separately from the dry/wet and source crossfades.
        let rate = f64::from(modulated_knob(&controls.ring_rate, offsets[1]));
        self.rate += (rate - self.rate) * f64::from(step);
        let phase = self.phase;
        let hz = self.rate.min(f64::from(ultra_modulation::max_modulator_hz(sample_rate)));
        self.phase = (phase + hz / f64::from(sample_rate)).fract();
        if self.mix == 0.0 {
            return raw[lane];
        }
        let signal = |source| match source {
            RingSource::Sine => [(phase * std::f64::consts::TAU).sin() as f32; 2],
            RingSource::Oscillator(index) => raw[index],
            RingSource::Lfo(index) => [lfos[index]; 2],
        };
        let current = signal(self.source);
        let previous = if self.source_mix < 1.0 {
            signal(self.previous)
        } else {
            current
        };
        std::array::from_fn(|ch| {
            let carrier = previous[ch] * (1.0 - self.source_mix) + current[ch] * self.source_mix;
            let input = raw[lane][ch];
            input * (1.0 - self.mix) + input * carrier * self.mix
        })
    }
}

pub(crate) struct Runtime {
    lanes: [Lane; 3],
    span: u64,
    modulator: Modulator,
    motion: surprise_controls::motion::Runtime,
    motion_sr: f32,
    filters: FilterRack<5>,
    circuit_values:[[f32;circuit::WIDTH];2],
    feeds: [FeedSwitch; 5],
    bypass_input:surprise_dsp::Delay,
    filter_latency:usize,
    previous: [[f32; 2]; 3],
    fm: [f32; 6],
    wave_fm: [WaveFm; 3],
    rings: [RingMod; 3],
    step: f32,
    fm_smooth: f32,
    master_smooth: f32,
    master: f32,
    bypass: f32,
    pub sources: [f32; LOCAL_SOURCE_COUNT],
    pub(crate) rack_signals: mirror_rack_modulation::Signals,
    head_tick: usize,
    modulated_sources: bool,
    source_offsets: [f32; TARGET_LABELS.len() - ENVELOPE_TARGET_START],
    last_offsets: [f32; SPECTRAL_END],
    ring_rate_offsets: [f32; 3],
    pitch_offsets: [f32; 3],
    filter_wet_offsets: [f32; 2],
    peaks: [f32; 3],
}

fn modulated_knob(param: &FloatParam, offset: f32) -> f32 {
    if offset == 0.0 {
        param.value()
    } else {
        param.preview_plain((param.modulated_normalized_value() + offset).clamp(0.0, 1.0))
    }
}

impl Runtime {
    #[cfg(feature = "embedded")]
    pub(crate) fn unbypassed_gain(&self) -> f32 {
        1.0 - self.bypass
    }

    pub(crate) fn new(sr:f32,c:&UltraControls)->Self{Self::new_mode(sr,c,true)}
    pub(crate) fn new_mode(sr:f32,c:&UltraControls,offline:bool)->Self{Self::new_config(sr,c,offline,surprise_dsp::HOP)}
    pub(crate) fn new_config(sr:f32,c:&UltraControls,offline:bool,maximum_block:usize)->Self{
        Self {
            lanes: std::array::from_fn(|i| Lane::new(sr, &c.oscillators[i])),
            span: 0,
            modulator: Modulator::new(sr),
            motion: Default::default(),
            motion_sr: sr,
            feeds: Default::default(),
            circuit_values:[[f32::NAN;circuit::WIDTH];2],
            filters: FilterRack::with_configuration(
                sr, offline, maximum_block,
                std::array::from_fn(|i| c.filters[i].surprise.meter.clone()),
            ),
            bypass_input:surprise_dsp::Delay::new(surprise_dsp::MAX_LATENCY),filter_latency:0,
            previous: [[0.; 2]; 3],
            fm: [0.; 6],
            wave_fm: std::array::from_fn(|i| WaveFm::new(&c.oscillators[i])),
            rings: std::array::from_fn(|i| RingMod::new(i, &c.oscillators[i])),
            step: 1. / (0.02 * sr),
            fm_smooth: 1. - (-1. / (0.01 * sr)).exp(),
            master_smooth: 1. - (-1. / (0.015 * sr)).exp(),
            master: c.master.value(),
            bypass: if c.bypass.value() { 1. } else { 0. },
            sources: [0.; LOCAL_SOURCE_COUNT],
            rack_signals: [0.; mirror_rack_modulation::SOURCE_COUNT],
            head_tick: 0,
            modulated_sources: false,
            source_offsets: [0.; TARGET_LABELS.len() - ENVELOPE_TARGET_START],
            last_offsets: [0.; SPECTRAL_END],
            ring_rate_offsets: [0.; 3],
            pitch_offsets: [0.; 3],
            filter_wet_offsets: [0.; 2],
            peaks: [0.; 3],
        }
    }
    pub(crate) fn filter_latency(&self,c:&UltraControls)->u32{
        self.filters.latency_samples(&c.filters, c.filter_order.value() as u8) as u32
    }
    pub(crate) fn reset_filters(&mut self){self.filters.reset();self.bypass_input.clear();}
    pub(crate) fn reset(&mut self, c: &UltraControls) {
        for (lane, p) in self.lanes.iter_mut().zip(&c.oscillators) {
            lane.reset(p);
        }
        self.modulator.reset();
        self.feeds = Default::default();
        self.circuit_values=[[f32::NAN;circuit::WIDTH];2];
        self.filters.reset();
        self.bypass_input.clear();self.filter_latency=0;
        self.previous = [[0.; 2]; 3];
        self.fm = [0.; 6];
        self.wave_fm = std::array::from_fn(|i| WaveFm::new(&c.oscillators[i]));
        self.rings = std::array::from_fn(|i| RingMod::new(i, &c.oscillators[i]));
        self.motion=Default::default();
        self.sources = [0.; LOCAL_SOURCE_COUNT];
        self.rack_signals.fill(0.);
        self.head_tick = 0;
        self.modulated_sources = false;
        self.source_offsets.fill(0.0);
        self.last_offsets.fill(0.0);
        self.ring_rate_offsets.fill(0.0);
        self.pitch_offsets.fill(0.0);
        self.filter_wet_offsets.fill(0.0);
        self.peaks = [0.; 3];
        self.master = c.master.value();
        self.bypass = if c.bypass.value() { 1. } else { 0. };
    }
    pub(crate) fn handle(&mut self, event: NoteEvent<()>, c: &UltraControls) {
        self.modulator.handle(event);
        for (lane, c) in self.lanes.iter_mut().zip(&c.oscillators) {
            lane.handle(event, c);
        }
    }
    fn modulator_settings(
        c: &UltraControls,
        offsets: &[f32; TARGET_LABELS.len() - ENVELOPE_TARGET_START],
    ) -> ([EnvelopeConfig; 4], [LfoConfig; 4]) {
        let env = std::array::from_fn(|i| {
            let p = &c.envelopes[i];
            let offset = &offsets[i * 4..];
            EnvelopeConfig {
                attack: modulated_knob(&p.attack, offset[0]),
                decay: modulated_knob(&p.decay, offset[1]),
                sustain: modulated_knob(&p.sustain, offset[2]),
                release: modulated_knob(&p.release, offset[3]),
            }
        });
        let lfo = std::array::from_fn(|i| {
            let p = &c.lfos[i];
            let offset = &offsets[(LFO_TARGET_START - ENVELOPE_TARGET_START) + i * 2..];
            LfoConfig {
                hz: modulated_knob(&p.hz, offset[0]),
                shape: p.shape.value() as u8,
                retrigger: p.retrigger.value(),
                start_phase: p.start_phase.value(),
                sync: p.sync.value(),
                beats: modulated_knob(&p.beats, offset[1]),
            }
        });
        (env, lfo)
    }

    pub(crate) fn begin_span(&mut self, c: &UltraControls, d: &UltraDisplay) -> RenderSettings {
        for (lane, (oscillator, display)) in self
            .lanes
            .iter_mut()
            .zip(c.oscillators.iter().zip(&d.engines))
        {
            if display.reset_requested.swap(false, Ordering::Relaxed) {
                lane.reset(oscillator);
            }
        }
        self.prepare_span(c)
    }

    fn prepare_span(&mut self, c: &UltraControls) -> RenderSettings {
        self.span = self.span.wrapping_add(1);
        let (envelopes, lfos) =
            Self::modulator_settings(c, &[0.; TARGET_LABELS.len() - ENVELOPE_TARGET_START]);
        let mut settings = RenderSettings {
            motion: surprise_controls::motion::Config::new(&c.motion),
            engines: std::array::from_fn(|i| {
                let osc = &c.oscillators[i];
                let mut engine = EngineSettings::read(&osc.engine, Some(self.span));
                // Internal sources are mono. A previous Side selection must
                // never null them, including after host automation.
                if osc.audio_feed.value() != 0 {
                    engine.original.source = ifs_dsp::Source::Mid;
                    engine.su3.source = ifs_dsp::Source::Mid;
                }
                engine
            }),
            envelopes,
            lfos,
            routes: [ActiveRoute::default(); MODULATION_ROUTE_COUNT],
            route_count: 0,
            modulates_sources: false,
            output_depths: [[0.; 4]; 3],
        };
        for route in &c.routes {
            let source = route.source_index();
            let target = route.target_index();
            if !(1..=self.sources.len()).contains(&source) || target == 0 {
                continue;
            }
            let depth = route.amount.value();
            settings.routes[settings.route_count] = ActiveRoute {
                source,
                target,
                depth,
            };
            settings.route_count += 1;
            settings.modulates_sources |= (ENVELOPE_TARGET_START..BASE_TARGET_END).contains(&target);
            if source <= 4 && matches!(target, 7 | 15 | 23) {
                settings.output_depths[target / 8][source - 1] += depth;
            }
        }
        settings
    }

    #[cfg(test)]
    fn frame(&mut self, input: [f32; 2], c: &UltraControls, tempo: f32) -> [f32; 2] {
        let settings = self.prepare_span(c);
        self.frame_prepared(input, c, &settings, tempo)
    }

    pub(crate) fn frame_prepared(
        &mut self,
        input: [f32; 2],
        c: &UltraControls,
        settings: &RenderSettings,
        tempo: f32,
    ) -> [f32; 2] {
        self.frame_with_lane_a_level(input, c, settings, tempo, 0.)
    }

    pub(crate) fn frame_with_lane_a_level(
        &mut self,
        input: [f32; 2],
        c: &UltraControls,
        settings: &RenderSettings,
        tempo: f32,
        lane_a_level_offset: f32,
    ) -> [f32; 2] {
        let mut external = mirror_rack_modulation::Offsets::default();
        external.add(MIXER_LEVEL_TARGET_START as u32, lane_a_level_offset);
        self.frame_with_modulation(input, c, settings, tempo, &external)
    }

    pub(crate) fn frame_with_modulation(
        &mut self,
        input: [f32; 2],
        c: &UltraControls,
        settings: &RenderSettings,
        tempo: f32,
        external: &mirror_rack_modulation::Offsets,
    ) -> [f32; 2] {
        let input = input.map(|x| if x.is_finite() { x } else { 0. });
        let (env, lfo) = if self.modulated_sources {
            Self::modulator_settings(c, &self.source_offsets)
        } else {
            (settings.envelopes, settings.lfos)
        };
        self.sources[34..40].copy_from_slice(&self.motion.frame(&settings.motion,self.motion_sr,tempo));
        self.sources[..10].copy_from_slice(&self.modulator.frame(input, &env, &lfo, tempo));
        // Numeric color sources are the previous control sample: feedback has
        // an explicit delay, independent of destination and oscillator order.
        use mirror_rack_modulation as rack;
        self.sources[10..16].copy_from_slice(&self.rack_signals[rack::HEAD_COLOR..rack::HEAD_COLOR + 6]);
        self.sources[16..34].copy_from_slice(&self.rack_signals[rack::HEAD_RGB..rack::HEAD_RGB + 18]);
        // Read the note pitch before routing this sample so a pitch-to-rate
        // connection cannot feed its own result back into the tracker.
        for (i, osc) in c.oscillators.iter().enumerate() {
            let rate = if osc.trigger.value() == 1 && osc.enabled.value() {
                self.lanes[i].midi.latest_rate_with_scale(&osc.engine, settings.engines[i].pitch_scale)
            } else {
                None
            };
            self.sources[MIDI_PITCH_START - 1 + i] = rate.map_or(0., ultra_modulation::pitch_value);
        }
        let mut dest = [0.0f32; TARGET_END];
        let mut voice_output_other = [0.0; 3];
        for offset in external.iter() {
            let target = offset.target as usize;
            if target > 0 && target < dest.len() {
                dest[target] += offset.amount;
                if matches!(target, 7 | 15 | 23) {
                    voice_output_other[target / 8] += offset.amount;
                }
            }
        }
        for route in &settings.routes[..settings.route_count] {
            let contribution = self.sources[route.source - 1] * route.depth;
            dest[route.target] += contribution;
            if route.source > 4 && matches!(route.target, 7 | 15 | 23) {
                voice_output_other[route.target / 8] += contribution;
            }
        }
        // Publish the last sample of each span, including summed rack and local routes.
        self.last_offsets.copy_from_slice(&dest[..SPECTRAL_END]);
        self.ring_rate_offsets.copy_from_slice(&dest[RING_RATE_START..PITCH_BEND_START]);
        self.pitch_offsets.copy_from_slice(&dest[PITCH_BEND_START..FILTER_WET_START]);
        self.filter_wet_offsets.copy_from_slice(&dest[FILTER_WET_START..FM_SINE_START]);
        // Modulators use the previous sample's offsets. This defines timing
        // for reciprocal connections and lets a source modulate its own rate.
        let external_modulates_sources = external.iter().any(|offset| {
            (ENVELOPE_TARGET_START..TARGET_LABELS.len()).contains(&(offset.target as usize))
        });
        if self.modulated_sources || settings.modulates_sources || external_modulates_sources {
            self.source_offsets
                .copy_from_slice(&dest[ENVELOPE_TARGET_START..BASE_TARGET_END]);
        }
        self.modulated_sources = settings.modulates_sources || external_modulates_sources;
        let step = self.step;
        let mut modulation: [EngineMod; 3] = std::array::from_fn(|i| EngineMod {
            offsets: std::array::from_fn(|j| dest[1 + i * 8 + j]),
            fm_hz: external.get(rack::FM_INPUT_BASE + i as u32).clamp(-4., 4.) * 4000.,
            bend_offsets: std::array::from_fn(|j| dest[BEND_RANGE_TARGET_START + i * 2 + j]),
            pitch_scale: (self.pitch_offsets[i] != 0.).then(|| {
                pitch_ratio(c.oscillators[i].engine.modulated_pitch(self.pitch_offsets[i]))
            }),
            external_voice_amp: false,
            stepped_pitch: false,
        });
        // Read the previous output for both directions of reciprocal FM.
        for (dst, inputs) in FM_INPUTS.iter().enumerate() {
            let o = &c.oscillators[dst];
            let source = o.fm_source.value();
            let start = FM_SINE_START + dst * 2;
            modulation[dst].fm_hz += self.wave_fm[dst].frame(
                o, [dest[start], dest[start + 1]], &self.sources[4..8], self.motion_sr, self.fm_smooth, step,
            );
            for (slot, &i) in inputs.iter().enumerate() {
                let src = OscillatorControls::RING_SOURCES[dst][slot];
                let depth = if source == 0 || source == 2 + slot as i32 {
                    (c.fm[i].depth.value() + dest[FM_TARGET_START + i] * 4000.).clamp(-4000., 4000.)
                } else {
                    0.
                };
                self.fm[i] += (depth - self.fm[i]) * self.fm_smooth;
                modulation[dst].fm_hz +=
                    (self.previous[src][0] + self.previous[src][1]) * 0.5 * self.fm[i];
            }
        }
        for (i, lane) in self.lanes.iter_mut().enumerate() {
            let depths = settings.output_depths[i];
            let output_routing =
                depths
                    .iter()
                    .any(|&depth| depth != 0.0)
                    .then_some(midi::VoiceOutputMod {
                        envelopes: &env,
                        depths,
                        other_offset: voice_output_other[i],
                    });
            let feed = c.oscillators[i].audio_feed.value() as usize;
            let (dry, generated) = self.feeds[i].frame(if feed==0 {0} else {feed+1}, step, input, &self.sources);
            let audio = if dry==1. { input } else { std::array::from_fn(|ch| input[ch]*dry+generated[ch]) };
            lane.frame(
                audio,
                &c.oscillators[i],
                &settings.engines[i],
                modulation[i],
                output_routing,
                step,
            );
        }
        let raw: [[f32; 2]; 3] = std::array::from_fn(|i| self.lanes[i].tap);
        // Oscillator sources use pre-ring taps, so reciprocal pairs have no
        // order bias. Both sources follow this lane's normal mixer and filters.
        let signals: [[f32; 2]; 3] = std::array::from_fn(|i| {
            let bank = &c.oscillators[i];
            let offsets = [dest[30 + i], dest[RING_RATE_START + i]];
            let inserted = self.rings[i].frame(i, &raw, &self.sources[4..8], bank, offsets, self.motion_sr, step);
            let pan = (bank.pan.value() + dest[8 + i * 8]).clamp(-1., 1.);
            let level = (bank.level.value() + dest[MIXER_LEVEL_TARGET_START + i]).clamp(0., 1.);
            let gains = [(1. - pan).sqrt(), (1. + pan).sqrt()];
            self.previous[i] = inserted;
            std::array::from_fn(|ch| inserted[ch] * level * gains[ch])
        });
        for (peak, signal) in self.peaks.iter_mut().zip(signals) {
            *peak = peak.max(signal[0].abs()).max(signal[1].abs());
        }
        let configs = std::array::from_fn(|i| {
            let p = &c.filters[i];
            let cutoff_offset = dest[FILTER_TARGET_START + i * 2];
            let resonance_offset = dest[FILTER_TARGET_START + i * 2 + 1];
            FilterConfig {
                enabled: p.enabled.value(),
                mode: p.mode(),
                spectral: p.spectral_kind().map(|kind| {
                    let start = spectral_start(i, kind);
                    p.spectral_settings(kind, &dest[start..start + 9])
                }),
                circuit: if let Some(k)=p.design(){
                    let start=circuit_params::first(i,k);
                    let offsets=&dest[start..start+circuit::WIDTH];
                    let settings=p.banks[k].read(offsets,p.oversample.value());
                    self.circuit_values[i]=std::array::from_fn(|j|if offsets[j]!=0.{settings.values[j]}else{f32::NAN});
                    settings
                } else {Default::default()},
                cutoff: (if cutoff_offset == 0. {
                    p.cutoff.value()
                } else {
                    p.cutoff.value() * 2.0f32.powf(cutoff_offset * 10.)
                })
                .clamp(20., 20000.),
                resonance: (p.resonance.value() + resonance_offset).clamp(0., 1.),
                wet: (p.wet.value() + self.filter_wet_offsets[i]).clamp(0., 1.),
            }
        });
        // Two extra inputs use the same parallel/serial and latency paths as
        // oscillator sends. Direct lanes and the other filter remain independent.
        let mut buses = [signals[0], signals[1], signals[2], [0.;2], [0.;2]];
        let routes = [c.oscillators[0].route.value() as u8, c.oscillators[1].route.value() as u8,
                      c.oscillators[2].route.value() as u8, 1, 2];
        for bus in 0..2 {
            let feed = c.filters[bus].audio_feed.value() as usize;
            let (gain, audio) = self.feeds[3+bus].frame(feed, step, input, &self.sources);
            if gain != 1. {
                for i in 0..3 {
                    if routes[i] as usize == bus+1 { buses[i] = signals[i].map(|x| x*gain); }
                }
            }
            buses[3+bus]=audio;
        }
        let filter_latency=self.filter_latency(c)as usize;if filter_latency!=self.filter_latency{self.bypass_input.clear();self.filter_latency=filter_latency;}let delayed_input=self.bypass_input.frame(input,filter_latency);
        let sum = self
            .filters
            .process(buses, routes, c.filter_order.value() as u8, configs);
        self.master +=
            ((c.master.value() + dest[29]).clamp(0., 1.) - self.master) * self.master_smooth;
        self.bypass += ((if c.bypass.value() { 1. } else { 0. }) - self.bypass).clamp(-step, step);
        let output = std::array::from_fn(|i| {
            let x = sum[i] * self.master * (1. - self.bypass) + delayed_input[i] * self.bypass;
            if x.is_finite() {
                x
            } else {
                0.
            }
        });
        self.update_rack_signals(c, raw, output);
        output
    }

    fn update_rack_signals(&mut self, c: &UltraControls, raw: [[f32; 2]; 3], output: [f32; 2]) {
        use mirror_rack_modulation as rack;
        self.rack_signals[rack::ENV..rack::ENV + 4].copy_from_slice(&self.sources[..4]);
        self.rack_signals[rack::MACRO..rack::MACRO+4].copy_from_slice(&self.sources[34..38]);
        self.rack_signals[rack::SEQ..rack::SEQ+2].copy_from_slice(&self.sources[38..40]);
        self.rack_signals[rack::LFO..rack::LFO + 4].copy_from_slice(&self.sources[4..8]);
        self.rack_signals[rack::INPUT_AMPLITUDE] = self.sources[8];
        self.rack_signals[rack::INPUT_PITCH] = self.sources[9];
        self.rack_signals[RACK_MIDI_PITCH..RACK_MIDI_PITCH + 3]
            .copy_from_slice(&self.sources[MIDI_PITCH_START - 1..]);
        self.rack_signals[rack::OUTPUT_AUDIO] = (output[0] + output[1]) * 0.5;
        for (lane, sample) in raw.into_iter().enumerate() {
            self.rack_signals[rack::OSC_AUDIO + lane] = (sample[0] + sample[1]) * 0.5;
        }
        // The readouts apply perceptual color transforms. A fixed 16-sample
        // control clock keeps these off the hottest per-sample DSP path.
        if self.head_tick == 0 {
            for lane in 0..3 {
                let colors = self.lanes[lane].head_colors(&c.oscillators[lane]);
                self.rack_signals[rack::HEAD_RGB + lane * 6..rack::HEAD_RGB + lane * 6 + 6]
                    .copy_from_slice(&colors);
                for head in 0..2 {
                    let rgb: [u32; 3] = std::array::from_fn(|channel| {
                        (colors[head * 3 + channel] * 255.).round() as u32
                    });
                    self.rack_signals[rack::HEAD_COLOR + lane * 2 + head] =
                        ((rgb[0] << 16) | (rgb[1] << 8) | rgb[2]) as f32 / 16_777_215.;
                }
            }
        }
        self.head_tick = (self.head_tick + 1) % 16;
    }
    #[cfg(feature = "embedded")]
    pub(crate) fn pitch_readout(&self) -> (f32, f32) {
        (self.modulator.pitch_hz(), self.modulator.pitch_confidence())
    }

    pub(crate) fn publish(&mut self, c: &UltraControls, d: &UltraDisplay) {
        // Publish applied values for assigned routes, including when the
        // source has returned to zero. The editor otherwise shows the base.
        for (dst, value) in d.offsets.iter().zip(self.last_offsets) {
            dst.store(value.to_bits(), Ordering::Relaxed);
        }
        let filter_targets = self.filters.parameter_targets();
        let mut filter_values = [f32::NAN; 4];
        let mut fm_depths = [f32::NAN; 6];
        let mut wave_routed = self.wave_fm.each_ref().map(|sine| sine.routed);
        let mut ring_routed = std::array::from_fn::<_, 3, _>(|i| [
            self.last_offsets[30 + i] != 0.,
            self.ring_rate_offsets[i] != 0.,
        ]);
        for route in &c.routes {
            if !(1..=self.sources.len()).contains(&route.source_index())
                || route.amount.value() == 0.0
            {
                continue;
            }
            let target = route.target_index();
            if (FM_SINE_START..TARGET_END).contains(&target) {
                let slot = target - FM_SINE_START;
                wave_routed[slot / 2][slot % 2] = true;
            } else if (30..33).contains(&target) {
                ring_routed[target - 30][0] = true;
            } else if (RING_RATE_START..PITCH_BEND_START).contains(&target) {
                ring_routed[target - RING_RATE_START][1] = true;
            } else if (FILTER_TARGET_START..FILTER_TARGET_START + filter_values.len()).contains(&target) {
                let i = target - FILTER_TARGET_START;
                if filter_targets[i] >= 0.0 {
                    filter_values[i] = filter_targets[i];
                }
            } else if (FM_TARGET_START..MIXER_LEVEL_TARGET_START).contains(&target) {
                let i = target - FM_TARGET_START;
                fm_depths[i] = self.fm[i];
            }
        }
        d.set_modulated_knobs(filter_values, fm_depths);
        for (i, sine) in self.wave_fm.iter().enumerate() {
            for (j, value) in [sine.amount, sine.rate as f32].into_iter().enumerate() {
                let live = if wave_routed[i][j] && c.modulation_target_available(FM_SINE_START + i * 2 + j) {
                    value
                } else {
                    f32::NAN
                };
                d.wave_fm_values[i][j].store(live.to_bits(), Ordering::Relaxed);
            }
        }
        for (i, ring) in self.rings.iter().enumerate() {
            let values = [ring.mix, ring.rate as f32];
            for (j, value) in values.into_iter().enumerate() {
                let live = if ring_routed[i][j] { value } else { f32::NAN };
                d.ring_values[i][j].store(live.to_bits(), Ordering::Relaxed);
            }
        }
        for i in 0..2 {
            let offset = self.filter_wet_offsets[i];
            let wet = if offset == 0. { f32::NAN } else { (c.filters[i].wet.value() + offset).clamp(0., 1.) };
            d.filter_wet[i].store(wet.to_bits(), Ordering::Relaxed);
            if c.filters[i].design().is_some() {
                for (dst, sample) in d.circuit_trace[i].iter().zip(self.filters.circuit_trace(i)) {
                    for (channel, value) in dst.iter().zip(sample) {
                        channel.store(value.to_bits(), Ordering::Relaxed);
                    }
                }
                for (dst,v) in d.circuit_values[i].iter().zip(self.circuit_values[i]) {
                    dst.store(v.to_bits(),Ordering::Relaxed);
                }
            }
        }
        for i in 0..3 {
            let lane = &mut self.lanes[i];
            let bank = &c.oscillators[i];
            let display = &d.engines[i];
            let peak = std::mem::take(&mut self.peaks[i]);
            let pitch = (self.pitch_offsets[i] != 0.)
                .then(|| bank.engine.modulated_pitch(self.pitch_offsets[i]));
            display.effective_pitch.store(pitch.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
            if !display.open.load(Ordering::Relaxed) {
                continue;
            }
            let mode = bank.engine.mode.value();
            let (feedback, output) = if !bank.enabled.value() {
                (None, None)
            } else if bank.trigger.value() == 0 {
                (lane.free.modulated_feedback(mode), lane.free.modulated_free_output())
            } else {
                (lane.midi.effective_feedback(mode), lane.midi.effective_output_level())
            };
            display.effective_feedback.store(
                feedback.unwrap_or(f32::NAN).to_bits(),
                Ordering::Relaxed,
            );
            display
                .effective_output
                .store(output.unwrap_or(f32::NAN).to_bits(), Ordering::Relaxed);
            display.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
            let snapshot = if bank.trigger.value() == 0 {
                lane.free.snapshot()
            } else {
                lane.midi.snapshot().unwrap_or_else(|| lane.free.snapshot())
            };
            display.publish_encoded(
                snapshot,
                crate::dominant_engine(bank.engine.effective_engine_blend()),
                bank.engine.color_encoding(),
            );
            let range = if bank.trigger.value() == 2 {
                (0, 127)
            } else {
                lane.midi.keyboard_range(&bank.engine)
            };
            display
                .midi_min_note
                .store(range.0 as u32, Ordering::Relaxed);
            display
                .midi_max_note
                .store(range.1 as u32, Ordering::Relaxed);
            display
                .midi_notes
                .store(lane.midi.active_notes() as u32, Ordering::Relaxed);
            let scale = pitch.map_or_else(|| bank.engine.pitch_scale(), pitch_ratio);
            display.midi_rate.store(
                (if bank.trigger.value() == 2 {
                    bank.engine.pitched_rate_with_scale(bank.engine.visual_rate(), self.motion_sr, scale)
                } else {
                    lane.midi.latest_rate_with_scale(&bank.engine, scale).unwrap_or(0.)
                })
                .to_bits(),
                Ordering::Relaxed,
            );
        }
        for (dst, src) in d.sources.iter().zip(self.sources) {
            dst.store(src.to_bits(), Ordering::Relaxed);
        }
        for (i, display) in d.lfos.iter().enumerate() {
            let (phase, hz, history) = self.modulator.lfo_display(i);
            display.phase.store(phase.to_bits(), Ordering::Relaxed);
            display.hz.store(hz.to_bits(), Ordering::Relaxed);
            if c.lfos[i].shape.value() == 4 {
                for (dst, value) in display.history.iter().zip(history) {
                    dst.store(value.to_bits(), Ordering::Relaxed);
                }
            }
        }
        d.pitch
            .store(self.modulator.pitch_hz().to_bits(), Ordering::Relaxed);
        d.confidence.store(
            self.modulator.pitch_confidence().to_bits(),
            Ordering::Relaxed,
        );
    }
}
pub struct ColorDistortionUltra {
    pub(crate) controls: Arc<UltraControls>,
    pub(crate) display: Arc<UltraDisplay>,
    runtime: Box<Runtime>,
    transport_clock:surprise_dsp::Transport,
}
impl Default for ColorDistortionUltra {
    fn default() -> Self {
        let controls = Arc::new(UltraControls::for_insert(
            cfg!(feature = "midi-instrument"), true,
        ));
        Self {
            runtime: Box::new(Runtime::new(48000., &controls)),
            transport_clock:Default::default(),
            controls,
            display: Arc::new(UltraDisplay::default()),
        }
    }
}
impl Plugin for ColorDistortionUltra {
    const NAME: &'static str = if cfg!(feature = "midi-instrument") {
        "Color Distortion Original (midi)"
    } else {
        "Color Distortion Original (audio)"
    };
    const VENDOR: &'static str = InterferenceFeedback::VENDOR;
    const URL: &'static str = "https://prismals.net";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = InterferenceFeedback::AUDIO_IO_LAYOUTS;
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> {
        self.controls.clone()
    }
    fn filter_state(state: &mut PluginState) {
        crate::restore_ultra_transform_defaults(state, "");
        state
            .params
            .retain(|id, _| !crate::presets::is_retired_ultra_param(id));
        for filter in 1..=2 {
            state
                .params
                .entry(format!("filter_comb_{filter}"))
                .or_insert(ParamValue::Bool(false));
        }
        for oscillator in 1..=3 {
            state
                .params
                .entry(format!("engine_color_order_{oscillator}"))
                .or_insert(ParamValue::I32(0));
            state
                .params
                .entry(format!("engine_palette21_{oscillator}"))
                .or_insert(ParamValue::Bool(false));
            state
                .params
                .entry(format!("engine_anna_{oscillator}"))
                .or_insert(ParamValue::Bool(false));
            state
                .params
                .entry(format!("engine_moth_mode_{oscillator}"))
                .or_insert(ParamValue::I32(0));
            state
                .params
                .entry(format!("engine_glissando_ms_{oscillator}"))
                .or_insert(ParamValue::F32(0.0));
            state
                .params
                .entry(format!("engine_lab_clip_enabled_{oscillator}"))
                .or_insert(ParamValue::Bool(false));
            for (axis, default) in ["l", "a", "b"].into_iter().zip(LAB_CLIP_DEFAULT_OFFSETS) {
                state
                    .params
                    .entry(format!("engine_lab_clip_{axis}_{oscillator}"))
                    .or_insert(ParamValue::F32(default));
            }
        }
        for number in 1..=MODULATION_ROUTE_COUNT {
            state
                .params
                .entry(format!("mod_target_extended_{number}"))
                .or_insert(ParamValue::I32(0));
            state
                .params
                .entry(format!("mod_source_extended_{number}"))
                .or_insert(ParamValue::I32(0));
        }
        state
            .fields
            .entry(crate::ultra_presets::PRESET_NAME_FIELD.to_owned())
            .or_insert_with(|| "\"\"".to_owned());
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(crate::editor::UltraEditor::new(
            self.controls.clone(),
            self.display.clone(),
        )))
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        c: &BufferConfig,
        _: &mut impl InitContext<Self>,
    ) -> bool {
        if !c.sample_rate.is_finite() || !(8000.0..=768000.0).contains(&c.sample_rate) {
            return false;
        }
        self.runtime = Box::new(Runtime::new_config(c.sample_rate,&self.controls,c.process_mode==ProcessMode::Offline,c.max_buffer_size as usize));
        self.transport_clock=Default::default();
        self.display.set_sample_rate(c.sample_rate);
        true
    }
    fn reset(&mut self) {
        self.runtime.reset(&self.controls);
        self.display.clear_modulated_knobs();
    }
    fn deactivate(&mut self) {
        self.display.clear_modulated_knobs();
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let transport=context.transport();if self.transport_clock.check(transport.playing,transport.pos_samples(),buffer.samples()){self.runtime.reset_filters();}context.set_latency_samples(self.runtime.filter_latency(&self.controls));
        let tempo = context.transport().tempo.unwrap_or(120.) as f32;
        let settings = self.runtime.begin_span(&self.controls, &self.display);
        let side = aux.inputs.first_mut().map(|b| b.as_slice());
        let mut event = context.next_event();
        for (frame, mut samples) in buffer.iter_samples().enumerate() {
            while let Some(e) = event {
                if e.timing() as usize > frame {
                    break;
                }
                self.runtime.handle(e, &self.controls);
                event = context.next_event();
            }
            let auxiliary_left = side
                .as_ref()
                .and_then(|s| s.first())
                .and_then(|s| s.get(frame))
                .copied();
            let left =
                auxiliary_left.unwrap_or_else(|| samples.get_mut(0).map(|s| *s).unwrap_or(0.));
            let right = if auxiliary_left.is_some() {
                side.as_ref()
                    .and_then(|s| s.get(1))
                    .and_then(|s| s.get(frame))
                    .copied()
                    .unwrap_or(left)
            } else {
                samples.get_mut(1).map(|s| *s).unwrap_or(left)
            };
            let output =
                self.runtime
                    .frame_prepared([left, right], &self.controls, &settings, tempo);
            if samples.len() == 1 {
                *samples.get_mut(0).unwrap() = (output[0] + output[1]) * 0.5;
            } else {
                if let Some(x) = samples.get_mut(0) {
                    *x = output[0];
                }
                if let Some(x) = samples.get_mut(1) {
                    *x = output[1];
                }
            }
        }
        self.runtime.publish(&self.controls, &self.display);
        ProcessStatus::KeepAlive
    }
}
#[cfg(feature = "vst3")]
impl Vst3Plugin for ColorDistortionUltra {
    fn supports_sample_rate(sample_rate: f64) -> bool {
        sample_rate.is_finite() && (8000.0..=768000.0).contains(&sample_rate)
    }
    const VST3_CLASS_ID: [u8; 16] = if cfg!(feature = "midi-instrument") {
        *b"MiraClrUltraMid1"
    } else {
        *b"MiraClrUltraAud1"
    };
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = InterferenceFeedback::VST3_SUBCATEGORIES;
}
#[cfg(test)]
mod tests {
    use super::*;
    fn on(note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 0.8,
        }
    }
    fn off(note: u8) -> NoteEvent<()> {
        NoteEvent::NoteOff {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 0.,
        }
    }
    #[test]
    fn audio_feeds_use_live_samples_and_restore_the_original_bus() {
        let sources = std::array::from_fn(|i| (i as f32 - 20.)/20.);
        let stereo = [-0.4,0.8];
        let mut cable = FeedSwitch::default();
        assert_eq!(cable.frame(0,0.25,stereo,&sources),(1.,[0.;2]));
        for (i,index) in [0,1,2,3,4,5,6,7,38,39].into_iter().enumerate() {
            for _ in 0..4 { cable.frame(i+2,0.25,stereo,&sources); }
            assert_eq!(cable.frame(i+2,0.25,stereo,&sources),(0.,[sources[index];2]));
        }
        for _ in 0..4 { cable.frame(0,0.25,stereo,&sources); }
        assert_eq!(cable.frame(0,0.25,stereo,&sources),(1.,[0.;2]));
    }

    #[test]
    fn lfo_drives_oscillator_without_host_even_after_side_selection() {
        let c = audible(0);
        let osc = &c.oscillators[0];
        unsafe {
            osc.engine.source.as_ptr().set_normalized_value(1.);
            osc.engine.wet.as_ptr().set_normalized_value(0.);
            osc.audio_feed.as_ptr().set_normalized_value(osc.audio_feed.preview_normalized(5));
        }
        let mut rt = Runtime::new(8000.,&c);
        let mut peak = 0f32;
        for _ in 0..1024 {
            let y=rt.frame([0.;2],&c,120.);
            assert!(y[0].is_finite());
            peak=peak.max(y[0].abs());
        }
        assert!(peak>0.001);
    }

    #[test]
    fn filter_source_replaces_only_assigned_oscillators() {
        let c=audible(0);
        let osc=&c.oscillators[0];
        unsafe {
            osc.route.as_ptr().set_normalized_value(osc.route.preview_normalized(1));
            let feed=&c.filters[0].audio_feed;
            feed.as_ptr().set_normalized_value(feed.preview_normalized(1));
        }
        let mut rt=Runtime::new(8000.,&c);
        let input=[0.13,-0.41];
        for _ in 0..64 {
            assert_eq!(rt.frame(input,&c,120.),input.map(|x| x*c.master.value()));
        }
    }

    fn audible(mode: i32) -> UltraControls {
        let mut c = UltraControls::default();
        let bank = &mut c.oscillators[0];
        bank.trigger = IntParam::new("Mode", mode, IntRange::Linear { min: 0, max: 2 });
        let mut e = Controls::default();
        e.gain = FloatParam::new("Gain", 0.15, FloatRange::Linear { min: 0., max: 0.35 });
        e.rate = FloatParam::new(
            "Rate",
            173.,
            FloatRange::Linear {
                min: 2.,
                max: 4000.,
            },
        );
        e.wet = FloatParam::new("Wet", 1., FloatRange::Linear { min: 0., max: 1. });
        bank.engine = Arc::new(e);
        c
    }
    #[test]
    fn envelope_cutoff_routing_changes_rendered_audio(){
        fn render(depth:f32)->Vec<f32>{
            let c=audible(0);
            unsafe{
                c.oscillators[0].route.as_ptr().set_normalized_value(c.oscillators[0].route.preview_normalized(1));
                c.filters[0].enabled.as_ptr().set_normalized_value(1.);
                c.filters[0].cutoff.as_ptr().set_normalized_value(c.filters[0].cutoff.preview_normalized(120.));
                c.routes[0].source.as_ptr().set_normalized_value(c.routes[0].source.preview_normalized(1));
                c.routes[0].target.as_ptr().set_normalized_value(c.routes[0].target.preview_normalized(FILTER_TARGET_START as i32));
                c.routes[0].amount.as_ptr().set_normalized_value(c.routes[0].amount.preview_normalized(depth));
            }
            let mut r=Runtime::new(48000.,&c);r.handle(on(60),&c);
            (0..12000).map(|_|r.frame([0.;2],&c,120.)[0]).collect()
        }
        let dry=render(0.);let modulated=render(0.7);
        let difference:f32=dry.iter().zip(modulated).map(|(a,b)|(a-b).abs()).sum();
        assert!(difference>1.,"envelope changed no audio: {difference}");
    }

    #[test]
    fn zero_modulation_preserves_original_free_audio_exactly() {
        let c = audible(0);
        let mut r = Runtime::new(48000., &c);
        let mut reference = ColorEngine::new(48000., &c.oscillators[0].engine);
        for n in 0..4096 {
            let input = [(n as f32 * 0.1).sin() * 0.2, 0.1];
            assert_eq!(
                r.frame(input, &c, 120.),
                reference.frame(input[0], input[1], &c.oscillators[0].engine)
            );
        }
    }

    #[test]
    fn output_matrix_shapes_each_midi_lane_and_bypasses_zero_depth() {
        for lane_index in 0..3 {
            let mut mapped = audible(1);
            let mut clean = audible(1);
            mapped.oscillators.swap(0, lane_index);
            clean.oscillators.swap(0, lane_index);
            mapped.routes[0].source =
                IntParam::new("Envelope 1", 1, IntRange::Linear { min: 0, max: 10 });
            mapped.routes[0].target = IntParam::new(
                "Output",
                7 + 8 * lane_index as i32,
                IntRange::Linear { min: 0, max: 38 },
            );
            assert_eq!(mapped.routes[0].amount.value(), 1.);
            unsafe {
                let depth = &mapped.routes[0].amount;
                depth.as_ptr().set_normalized_value(depth.preview_normalized(0.));
            }
            let mut routed = Runtime::new(8000.0, &mapped);
            let mut reference = Runtime::new(8000.0, &clean);
            routed.handle(on(60), &mapped);
            reference.handle(on(60), &clean);
            for _ in 0..256 {
                assert_eq!(
                    routed.frame([0.0; 2], &mapped, 120.0),
                    reference.frame([0.0; 2], &clean, 120.0),
                );
            }
            assert_eq!(routed.lanes[lane_index].midi.effective_output_level(), None);

            mapped.routes[0].amount = FloatParam::new(
                "Depth",
                1.0,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            );
            routed.reset(&mapped);
            routed.handle(on(60), &mapped);
            routed.frame([0.0; 2], &mapped, 120.0);
            let level = routed.lanes[lane_index]
                .midi
                .effective_output_level()
                .unwrap();
            assert!((level - 0.35 / 80.0).abs() < 0.000001);
            for _ in 0..800 {
                routed.frame([0.0; 2], &mapped, 120.0);
            }
            routed.handle(off(60), &mapped);
            let mut tail = 0.0;
            for i in 0..1000 {
                let output = routed.frame([0.0; 2], &mapped, 120.0);
                if i >= 300 {
                    tail += output[0].abs() + output[1].abs();
                }
            }
            assert!(
                tail > 0.01,
                "Output route for lane {lane_index} lost its release"
            );
        }
    }

    #[test]
    fn envelope_can_open_oscillator_mixer_level_without_changing_its_tap() {
        let clean = audible(0);
        let mut mapped = audible(0);
        mapped.oscillators[0].level =
            FloatParam::new("Level", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 });
        mapped.routes[0].source = IntParam::new("Source", 1, IntRange::Linear { min: 0, max: 10 });
        mapped.routes[0].extended_target = IntParam::new(
            "Destination",
            ModRoute::target_values(MIXER_LEVEL_TARGET_START).1,
            IntRange::Linear {
                min: 0,
                max: (TARGET_LABELS.len() - MIXER_LEVEL_TARGET_START) as i32,
            },
        );
        mapped.routes[0].amount = FloatParam::new(
            "Depth",
            1.0,
            FloatRange::Linear {
                min: -1.0,
                max: 1.0,
            },
        );
        let mut baseline = Runtime::new(48000.0, &clean);
        let mut runtime = Runtime::new(48000.0, &mapped);
        assert_eq!(runtime.frame([0.0; 2], &mapped, 120.0), [0.0; 2]);
        baseline.frame([0.0; 2], &clean, 120.0);
        runtime.handle(on(60), &mapped);
        let mut energy = 0.0;
        for _ in 0..1024 {
            let reference = baseline.frame([0.0; 2], &clean, 120.0);
            let output = runtime.frame([0.0; 2], &mapped, 120.0);
            assert_eq!(output, reference.map(|sample| sample * runtime.sources[0]));
            assert_eq!(baseline.previous[0], runtime.previous[0]);
            energy += output[0].abs();
        }
        assert!(energy > 0.01);
        assert_eq!(mapped.oscillators[0].level.value(), 0.0);
    }
    #[test]
    fn envelope_can_speed_up_an_lfo_without_changing_its_saved_rate() {
        let clean = audible(0);
        let mut mapped = audible(0);
        mapped.routes[0].source = IntParam::new("Source", 1, IntRange::Linear { min: 0, max: 10 });
        mapped.routes[0].extended_target = IntParam::new(
            "Destination",
            ModRoute::target_values(LFO_TARGET_START).1,
            IntRange::Linear {
                min: 0,
                max: (TARGET_LABELS.len() - MIXER_LEVEL_TARGET_START) as i32,
            },
        );
        mapped.routes[0].amount = FloatParam::new(
            "Depth",
            1.0,
            FloatRange::Linear {
                min: -1.0,
                max: 1.0,
            },
        );
        let mut baseline = Runtime::new(48000.0, &clean);
        let mut runtime = Runtime::new(48000.0, &mapped);
        runtime.handle(on(60), &mapped);
        for _ in 0..2 {
            baseline.frame([0.0; 2], &clean, 120.0);
            runtime.frame([0.0; 2], &mapped, 120.0);
            assert_eq!(runtime.sources[4], baseline.sources[4]);
        }
        let mut difference: f32 = 0.0;
        for _ in 0..2048 {
            baseline.frame([0.0; 2], &clean, 120.0);
            runtime.frame([0.0; 2], &mapped, 120.0);
            difference = difference.max((runtime.sources[4] - baseline.sources[4]).abs());
        }
        assert!(difference > 0.1);
        assert_eq!(mapped.lfos[0].hz.value(), 1.0);
    }
    #[test]
    fn host_recall_defaults_new_fields_for_legacy_patches() {
        let mut state = PluginState {
            version: "0.1.0".into(),
            params: [("mod_target_1".into(), ParamValue::I32(25))].into(),
            fields: Default::default(),
        };
        ColorDistortionUltra::filter_state(&mut state);
        assert!(matches!(state.params["mod_target_1"], ParamValue::I32(25)));
        assert!(matches!(
            state.params["filter_wet_1"],
            ParamValue::F32(1.0)
        ));
        assert!(matches!(
            state.params["filter_all_pass_1"],
            ParamValue::Bool(false)
        ));
        assert!(matches!(
            state.params["filter_comb_1"],
            ParamValue::Bool(false)
        ));
        assert!(matches!(
            state.params["filter_comb_2"],
            ParamValue::Bool(false)
        ));
        for oscillator in 1..=3 {
            assert!(matches!(
                state.params[&format!("engine_color_order_{oscillator}")],
                ParamValue::I32(0)
            ));
            assert!(matches!(
                state.params[&format!("engine_palette21_{oscillator}")],
                ParamValue::Bool(false)
            ));
            assert!(matches!(
                state.params[&format!("engine_anna_{oscillator}")],
                ParamValue::Bool(false)
            ));
            assert!(matches!(
                state.params[&format!("engine_moth_mode_{oscillator}")],
                ParamValue::I32(0)
            ));
            assert!(matches!(
                state.params[&format!("engine_transpose_{oscillator}")],
                ParamValue::F32(0.0)
            ));
            assert!(matches!(
                state.params[&format!("engine_glissando_ms_{oscillator}")],
                ParamValue::F32(0.0)
            ));
        }
        assert!(matches!(
            state.params["mod_target_extended_1"],
            ParamValue::I32(0)
        ));
        assert_eq!(
            state.fields[crate::ultra_presets::PRESET_NAME_FIELD],
            "\"\""
        );
        state
            .params
            .insert("mod_target_extended_1".into(), ParamValue::I32(2));
        state
            .params
            .insert("engine_color_order_2".into(), ParamValue::I32(5));
        state
            .params
            .insert("engine_palette21_2".into(), ParamValue::Bool(true));
        state
            .params
            .insert("engine_anna_2".into(), ParamValue::Bool(true));
        state
            .params
            .insert("engine_moth_mode_2".into(), ParamValue::I32(2));
        state
            .params
            .insert("engine_octave_down_3".into(), ParamValue::Bool(true));
        state
            .params
            .insert("engine_glissando_ms_2".into(), ParamValue::F32(412.0));
        ColorDistortionUltra::filter_state(&mut state);
        assert!(matches!(
            state.params["engine_glissando_ms_2"],
            ParamValue::F32(412.0)
        ));
        assert!(matches!(
            state.params["engine_moth_mode_2"],
            ParamValue::I32(2)
        ));
        assert!(matches!(
            state.params["engine_anna_2"],
            ParamValue::Bool(true)
        ));
        assert!(matches!(
            state.params["engine_color_order_2"],
            ParamValue::I32(5)
        ));
        for oscillator in 1..=3 {
            assert!(matches!(
                state.params[&format!("engine_palette21_{oscillator}")],
                ParamValue::Bool(enabled) if enabled == (oscillator == 2)
            ));
            assert!(matches!(
                state.params[&format!("engine_transpose_{oscillator}")],
                ParamValue::F32(steps) if steps == (if oscillator == 3 { -12.0 } else { 0.0 })
            ));
        }
        assert!(matches!(
            state.params["mod_target_extended_1"],
            ParamValue::I32(2)
        ));
    }
    #[test]
    fn host_recall_ignores_retired_transform_parameters() {
        let mut state = PluginState {
            version: "0.2.15".into(),
            params: [
                ("engine_palette_enabled_1".into(), ParamValue::Bool(true)),
                ("engine_palette_r_1".into(), ParamValue::I32(0)),
                ("engine_palette_g_2".into(), ParamValue::I32(0)),
                ("engine_palette_b_3".into(), ParamValue::I32(0)),
                ("engine_vision_mode_1".into(), ParamValue::I32(1)),
                ("engine_vision_mode_2".into(), ParamValue::I32(2)),
                ("engine_vision_mode_3".into(), ParamValue::I32(3)),
                ("engine_color_order_1".into(), ParamValue::I32(2)),
            ]
            .into(),
            fields: Default::default(),
        };
        ColorDistortionUltra::filter_state(&mut state);
        assert!(!state
            .params
            .keys()
            .any(|id| id.starts_with("engine_palette_")));
        for oscillator in 1..=3 {
            assert!(!state
                .params
                .contains_key(&format!("engine_vision_mode_{oscillator}")));
        }
        assert!(matches!(
            state.params["engine_color_order_1"],
            ParamValue::I32(2)
        ));
    }

    #[test]
    fn host_recall_keeps_explicit_lab_clip_settings_and_defaults_legacy_lanes() {
        let mut state = PluginState {
            version: "0.2.9".into(),
            params: [
                ("engine_lab_clip_enabled_2".into(), ParamValue::Bool(true)),
                ("engine_lab_clip_l_2".into(), ParamValue::F32(-21.5)),
                ("engine_lab_clip_a_2".into(), ParamValue::F32(-96.0)),
                ("engine_lab_clip_b_2".into(), ParamValue::F32(87.5)),
            ]
            .into(),
            fields: Default::default(),
        };
        ColorDistortionUltra::filter_state(&mut state);
        for oscillator in 1..=3 {
            let customized = oscillator == 2;
            assert!(matches!(
                state.params[&format!("engine_lab_clip_enabled_{oscillator}")],
                ParamValue::Bool(enabled) if enabled == customized
            ));
            let offsets = if customized {
                [-21.5, -96.0, 87.5]
            } else {
                LAB_CLIP_DEFAULT_OFFSETS
            };
            for (axis, expected) in ["l", "a", "b"].into_iter().zip(offsets) {
                assert!(matches!(
                    state.params[&format!("engine_lab_clip_{axis}_{oscillator}")],
                    ParamValue::F32(value) if value == expected
                ));
            }
        }
    }
    #[test]
    fn lock_gates_but_ignores_key_pitch_and_accepts_all_keys() {
        let c = audible(2);
        let mut a = Runtime::new(48000., &c);
        let mut b = Runtime::new(48000., &c);
        assert_eq!(a.frame([0.; 2], &c, 120.), [0.; 2]);
        a.handle(on(12), &c);
        b.handle(on(127), &c);
        let mut energy = 0.;
        for _ in 0..4096 {
            let x = a.frame([0.; 2], &c, 120.);
            assert_eq!(x, b.frame([0.; 2], &c, 120.));
            energy += x[0].abs();
        }
        assert!(energy > 0.01);
        a.handle(off(12), &c);
        for _ in 0..2000 {
            a.frame([0.; 2], &c, 120.);
        }
        assert_eq!(a.frame([0.; 2], &c, 120.), [0.; 2]);
    }
    #[test]
    fn midi_and_lock_enforce_the_voice_limit_for_each_engine() {
        let mut controls = UltraControls::default();
        for trigger in [1, 2] {
            for (index, mode) in [SynthesisMode::Original, SynthesisMode::Su3]
                .into_iter()
                .enumerate()
            {
                let bank = &mut controls.oscillators[index];
                bank.enabled = BoolParam::new("Enabled", true);
                bank.trigger =
                    IntParam::new("Trigger", trigger, IntRange::Linear { min: 0, max: 2 });
                bank.engine = Arc::new(Controls {
                    mode: EnumParam::new("Engine", mode),
                    voice_limit: IntParam::new(
                        "Voices",
                        index as i32 * 3 + 1,
                        IntRange::Linear { min: 1, max: 16 },
                    ),
                    ..Controls::for_variant()
                });
            }
            let mut runtime = Runtime::new(48_000.0, &controls);
            for note in 60..66 {
                runtime.handle(on(note), &controls);
            }
            assert_eq!(runtime.lanes[0].midi.active_notes(), 1);
            assert_eq!(runtime.lanes[1].midi.active_notes(), 4);

            // Reducing the limit during playback also trims voices when
            // no further MIDI events arrive.
            Arc::get_mut(&mut controls.oscillators[1].engine)
                .unwrap()
                .voice_limit = IntParam::new("Voices", 1, IntRange::Linear { min: 1, max: 16 });
            runtime.frame([0.; 2], &controls, 120.);
            assert_eq!(runtime.lanes[1].midi.active_notes(), 1);
            assert_eq!(
                runtime.lanes[0]
                    .midi
                    .latest_rate(&controls.oscillators[0].engine),
                runtime.lanes[1]
                    .midi
                    .latest_rate(&controls.oscillators[1].engine)
            );
        }
    }
    #[test]
    fn host_ids_are_unique_and_do_not_alias_standard_plugin() {
        let c = UltraControls::default();
        let map = c.param_map();
        let mut ids = std::collections::HashSet::new();
        for (id, _, _) in map {
            assert!(ids.insert(id));
        }
        #[cfg(feature = "vst3")]
        assert_ne!(
            ColorDistortionUltra::VST3_CLASS_ID,
            InterferenceFeedback::VST3_CLASS_ID
        );
    }
    #[test]
    fn envelope_filter_routes_publish_each_controls_applied_target() {
        let mut c = audible(0);
        for (i, filter) in c.filters.iter_mut().enumerate() {
            filter.enabled = BoolParam::new("Enabled", true);
            filter.cutoff = FloatParam::new(
                "Cutoff",
                1000.0,
                FloatRange::Linear {
                    min: 20.0,
                    max: 20000.0,
                },
            );
            filter.resonance = FloatParam::new(
                "Resonance",
                [0.8, 0.2][i],
                FloatRange::Linear { min: 0.0, max: 1.0 },
            );
        }
        for (i, depth) in [0.8, -0.5, -0.2, 0.3].into_iter().enumerate() {
            let route = &mut c.routes[i];
            route.source = IntParam::new("Envelope 2", 2, IntRange::Linear { min: 0, max: 10 });
            route.target = IntParam::new(
                "Filter",
                (FILTER_TARGET_START + i) as i32,
                IntRange::Linear { min: 0, max: 38 },
            );
            route.amount = FloatParam::new(
                "Depth",
                depth,
                FloatRange::Linear {
                    min: -1.0,
                    max: 1.0,
                },
            );
        }
        let mut runtime = Runtime::new(8000.0, &c);
        let display = UltraDisplay::default();
        let live = |i: usize| display.filter_value(i / 2, i % 2);
        let tick = |runtime: &mut Runtime, c: &UltraControls, frames| {
            for _ in 0..frames {
                runtime.frame([0.0; 2], c, 120.0);
            }
            runtime.publish(c, &display);
            assert_eq!(
                std::array::from_fn::<_, 4, _>(live),
                runtime.filters.parameter_targets().map(Some),
            );
        };
        runtime.publish(&c, &display);
        assert!((0..4).all(|i| live(i).is_none()));
        tick(&mut runtime, &c, 16);
        let base = std::array::from_fn::<_, 4, _>(live);
        assert_eq!(base, [1000.0, 0.8, 1000.0, 0.2].map(Some));
        runtime.handle(on(60), &c);
        tick(&mut runtime, &c, 512);
        assert_eq!(
            live(0),
            Some(3600.0),
            "cutoff is capped for the sample rate"
        );
        assert!(live(1) < base[1]);
        assert!(live(2) < base[2]);
        assert!(live(3) > base[3]);

        let held_b_cutoff = live(2);
        runtime.handle(off(60), &c);
        tick(&mut runtime, &c, 1024);
        assert!(live(2) > held_b_cutoff && live(2) < base[2]);
        tick(&mut runtime, &c, 4096);
        assert_eq!(std::array::from_fn::<_, 4, _>(live), base);

        c.routes[0].amount = FloatParam::new(
            "Depth",
            0.0,
            FloatRange::Linear {
                min: -1.0,
                max: 1.0,
            },
        );
        runtime.publish(&c, &display);
        assert_eq!(live(0), None);
        assert_eq!(live(1), base[1]);
    }

    #[test]
    fn envelope_fm_publishes_the_applied_depth_through_release() {
        let mut c = audible(0);
        c.oscillators[1].fm_source = IntParam::new("FM", 2, IntRange::Linear { min: 0, max: 3 });
        c.routes[0].source = IntParam::new("Envelope 1", 1, IntRange::Linear { min: 0, max: 10 });
        c.routes[0].target = IntParam::new(
            "FM A to B",
            FM_TARGET_START as i32,
            IntRange::Linear { min: 0, max: 38 },
        );
        c.routes[0].amount = FloatParam::new(
            "Depth",
            0.5,
            FloatRange::Linear {
                min: -1.0,
                max: 1.0,
            },
        );
        let display = UltraDisplay::default();
        let mut runtime = Runtime::new(8000.0, &c);
        let live = |i: usize| f32::from_bits(display.fm_depths[i].load(Ordering::Relaxed));
        let tick = |runtime: &mut Runtime, frames| {
            for _ in 0..frames {
                runtime.frame([0.; 2], &c, 120.);
            }
            runtime.publish(&c, &display);
            assert_eq!(live(0), runtime.fm[0]);
            assert!(live(1).is_nan());
        };

        assert!(live(0).is_nan());
        tick(&mut runtime, 1);
        assert_eq!(live(0), 0.0);
        runtime.handle(on(60), &c);
        tick(&mut runtime, 512);
        let held = live(0);
        assert!(held > 1400.0);
        runtime.handle(off(60), &c);
        tick(&mut runtime, 1024);
        assert!(live(0) > 0.0 && live(0) < held * 0.8);
        tick(&mut runtime, 4096);
        assert!(live(0).abs() < 0.001);
        assert_eq!(c.fm[0].depth.value(), 0.0);
    }

    #[test]
    fn all_six_fm_connections_are_effective_and_disabled_is_exact() {
        for index in 0..6 {
            let mode = i32::from(cfg!(feature = "midi-instrument"));
            let mut c = audible(mode);
            let mut clean = audible(mode);
            for i in 1..3 {
                c.oscillators[i].enabled = BoolParam::new("On", true);
                c.oscillators[i].engine = c.oscillators[0].engine.clone();
                clean.oscillators[i].enabled = BoolParam::new("On", true);
                clean.oscillators[i].engine = clean.oscillators[0].engine.clone();
            }
            let mut base = Runtime::new(48000., &clean);
            let mut fm = Runtime::new(48000., &c);
            for o in &mut c.oscillators {
                o.fm_source = IntParam::new("FM", 0, IntRange::Linear { min: 0, max: 3 });
            }
            c.fm[index].depth = FloatParam::new(
                "Depth",
                1200.,
                FloatRange::Linear {
                    min: -4000.,
                    max: 4000.,
                },
            );
            base.handle(on(60), &clean);
            fm.handle(on(60), &c);
            let mut delta = 0.;
            for _ in 0..2048 {
                let a = base.frame([0.; 2], &clean, 120.);
                let b = fm.frame([0.; 2], &c, 120.);
                assert!(b.iter().all(|v| v.is_finite()));
                delta += (a[0] - b[0]).abs();
            }
            assert!(delta > 0.01, "FM route {index}");
        }
    }
}
#[cfg(test)]
#[path = "ultra_integration_tests.rs"]
mod integration_tests;

#[cfg(test)]
#[path = "ultra_host_tests.rs"]
mod host_tests;

#[cfg(test)]
mod ring_tests {
    use super::*;
    fn controls() -> UltraControls {
        let mut c = UltraControls::default();
        for (i, bank) in c.oscillators.iter_mut().enumerate() {
            bank.enabled = BoolParam::new("On", true);
            bank.ring_sine = BoolParam::new("Ring sine source", false);
            bank.trigger = IntParam::new("Trigger", 0, IntRange::Linear { min: 0, max: 2 });
            let mut e = Controls::default();
            e.rate = FloatParam::new(
                "Rate",
                110. + i as f32 * 67.,
                FloatRange::Linear {
                    min: 2.,
                    max: 4000.,
                },
            );
            e.gain = FloatParam::new("Gain", 0.3, FloatRange::Linear { min: 0., max: 0.35 });
            e.wet = FloatParam::new("Wet", 1., FloatRange::Linear { min: 0., max: 1. });
            bank.engine = Arc::new(e);
        }
        c
    }
    #[test]
    fn audio_rate_lfo_drives_fm_and_ring_from_the_same_sample() {
        let mut c = controls();
        let a = &mut c.oscillators[0];
        a.fm_source = IntParam::new("FM", FM_LFO_START + 2, IntRange::Linear { min: 0, max: 7 });
        a.fm_amount = FloatParam::new("Amount", 80., FloatRange::Linear { min: 0., max: 4000. });
        let b = &mut c.oscillators[1];
        b.ring_lfo = IntParam::new("LFO", 3, IntRange::Linear { min: 0, max: 4 });
        b.ring_amount = FloatParam::new("Mix", 1., FloatRange::Linear { min: 0., max: 1. });
        c.lfos[2].hz = FloatParam::new("Rate", 6000., FloatRange::Linear { min: 0.01, max: 20000. });
        c.lfos[2].shape = IntParam::new("Shape", 1, IntRange::Linear { min: 0, max: 4 });
        let mut runtime = Runtime::new(48000., &c);
        for n in 0..2048 {
            runtime.frame([0.; 2], &c, 120.);
            let wave = [-1., -0.5, 0., 0.5, 1., 0.5, 0., -0.5][n % 8];
            assert_eq!(runtime.sources[6], wave);
            assert_eq!(runtime.lanes[0].free.modulation.fm_hz, wave * runtime.wave_fm[0].amount);
            assert_eq!(runtime.previous[1], runtime.lanes[1].tap.map(|x| x * wave));
        }
        assert!(runtime.wave_fm[0].amount > 78.);
    }

    #[test]
    fn sine_multiplies_only_its_own_lane_and_respects_the_mixer() {
        let mut c = controls();
        for (i, bank) in c.oscillators.iter_mut().enumerate() {
            bank.ring_sine = BoolParam::new("Ring sine source", true);
            bank.ring_rate = FloatParam::new("Rate", [4., 200., 12000.][i], FloatRange::Linear {
                min: 0.1, max: MODULATOR_MAX_HZ,
            });
            bank.ring_amount = FloatParam::new("Mix", 1., FloatRange::Linear { min: 0., max: 1. });
            bank.level = FloatParam::new("Level", [0.5, 0., 1.][i], FloatRange::Linear {
                min: 0., max: 1.,
            });
        }
        let mut runtime = Runtime::new(48000., &c);
        for frame in 0..4096 {
            let out = runtime.frame([0.; 2], &c, 120.);
            for i in 0..3 {
                let phase = f64::from(c.oscillators[i].ring_rate.value()) * frame as f64 / 48000.;
                let sine = (std::f64::consts::TAU * phase).sin() as f32;
                for ch in 0..2 {
                    let expected = runtime.lanes[i].tap[ch] * sine;
                    assert!((runtime.previous[i][ch] - expected).abs() < 1e-6);
                }
            }
            for ch in 0..2 {
                let expected = 0.5 * runtime.previous[0][ch] + runtime.previous[2][ch];
                assert!((out[ch] - expected).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn sine_works_without_another_oscillator_and_never_adds_its_own_output() {
        let mut c = UltraControls::default();
        let bank = &mut c.oscillators[0];
        assert_eq!(bank.ring_source_for(0), RingSource::Sine);
        bank.ring_amount = FloatParam::new("Mix", 1., FloatRange::Linear { min: 0., max: 1. });
        let mut ring = RingMod::new(0, bank);
        let silent = [[0.; 2]; 3];
        assert_eq!(ring.frame(0, &silent, &[0.; 4], bank, [0.; 2], 48000., 1. / 960.), [0.; 2]);
        let input = [[0.25, -0.5], [0.; 2], [0.; 2]];
        let output = ring.frame(0, &input, &[0.; 4], bank, [0.; 2], 48000., 1. / 960.);
        assert_ne!(output, [0.; 2]);
        assert_eq!(output[1], -2. * output[0]);
    }

    #[test]
    fn ring_is_insert_on_target_and_keeps_source_unchanged() {
        let base = controls();
        let mut c = controls();
        c.oscillators[1].ring_amount =
            FloatParam::new("Ring", 1., FloatRange::Linear { min: 0., max: 1. });
        c.oscillators[1].ring_source =
            IntParam::new("Source", 0, IntRange::Linear { min: 0, max: 2 });
        let mut dry = Runtime::new(48000., &base);
        let mut ring = Runtime::new(48000., &c);
        let mut difference = 0.;
        for _ in 0..4096 {
            let a = dry.frame([0.; 2], &base, 120.);
            let b = ring.frame([0.; 2], &c, 120.);
            assert_eq!(ring.previous[0], dry.previous[0]);
            assert_eq!(ring.previous[2], dry.previous[2]);
            for ch in 0..2 {
                assert_eq!(
                    ring.previous[1][ch],
                    dry.previous[1][ch] * dry.previous[0][ch]
                );
            }
            difference += (a[0] - b[0]).abs();
        }
        assert!(difference > 0.1);
    }
    #[test]
    fn ring_amount_half_blends_dry_with_multiplication() {
        let base = controls();
        let mut c = controls();
        c.oscillators[1].ring_amount =
            FloatParam::new("Ring", 0.5, FloatRange::Linear { min: 0., max: 1. });
        c.oscillators[1].ring_source =
            IntParam::new("Source", 0, IntRange::Linear { min: 0, max: 2 });
        let mut dry = Runtime::new(48000., &base);
        let mut ring = Runtime::new(48000., &c);
        for _ in 0..2048 {
            dry.frame([0.; 2], &base, 120.);
            ring.frame([0.; 2], &c, 120.);
            for ch in 0..2 {
                let expected =
                    dry.previous[1][ch] * 0.5 + dry.previous[1][ch] * dry.previous[0][ch] * 0.5;
                assert_eq!(ring.previous[1][ch], expected);
            }
        }
    }
    #[test]
    fn ring_bypass_preserves_depth_and_reengages_after_fade() {
        let mut c = controls();
        let b = &mut c.oscillators[1];
        b.ring_amount = FloatParam::new("Ring", 0.65, FloatRange::Linear { min: 0., max: 1. });
        b.ring_bypass = BoolParam::new("Bypass", true);
        let mut runtime = Runtime::new(48000., &c);
        for _ in 0..1000 {
            runtime.frame([0.; 2], &c, 120.);
            assert_eq!(runtime.previous[1], runtime.lanes[1].tap);
        }
        c.oscillators[1].ring_bypass = BoolParam::new("Bypass", false);
        for _ in 0..1100 {
            runtime.frame([0.; 2], &c, 120.);
        }
        assert_eq!(runtime.rings[1].mix, 0.65);
        assert_eq!(c.oscillators[1].ring_amount.value(), 0.65);
    }
    #[test]
    fn reciprocal_ring_uses_same_preinsert_product_without_extra_return() {
        let mut c = controls();
        for (i, source) in [(0, 0), (1, 0)] {
            c.oscillators[i].ring_amount =
                FloatParam::new("Ring", 1., FloatRange::Linear { min: 0., max: 1. });
            c.oscillators[i].ring_source =
                IntParam::new("Source", source, IntRange::Linear { min: 0, max: 2 });
        }
        let mut r = Runtime::new(48000., &c);
        for _ in 0..4096 {
            let out = r.frame([0.; 2], &c, 120.);
            assert_eq!(r.previous[0], r.previous[1]);
            for ch in 0..2 {
                assert!(
                    (out[ch] - (r.previous[0][ch] + r.previous[1][ch] + r.previous[2][ch])).abs()
                        < 1e-6
                );
            }
        }
    }
}

#[cfg(test)]mod motion_tests{
 use super::*;use nih_plug::prelude::*;
 #[test]fn new_sources_reach_the_runtime_without_changing_legacy_registers(){let c=UltraControls::default();unsafe{c.motion.macros[0].value.as_ptr().set_normalized_value(1.);c.routes[0].motion_source.as_ptr().set_normalized_value(c.routes[0].motion_source.preview_normalized(1));c.routes[0].target.as_ptr().set_normalized_value(c.routes[0].target.preview_normalized(1));c.routes[0].amount.as_ptr().set_normalized_value(c.routes[0].amount.preview_normalized(0.5));}let mut r=Runtime::new(48000.,&c);let settings=r.prepare_span(&c);assert_eq!(settings.route_count,1);assert_eq!(settings.routes[0].source,35);assert_eq!(settings.routes[0].depth,0.5);for _ in 0..6000{r.frame_with_modulation([0.;2],&c,&settings,120.,&Default::default());}assert!(r.sources[34]>0.999);assert!(r.sources[38]>0.8);assert_eq!(c.routes[0].source.preview_plain(1.),10);assert_eq!(c.routes[0].extended_source.preview_plain(1.),24);}
}
