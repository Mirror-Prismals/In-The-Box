use crate::{
    ultra_controls::{
        decode_engine_target, HyacinthUltraControls, FILTER_TARGET_START, FM_PAIRS,
        FM_TARGET_START, LFO_RATE_TARGET_START, MASTER_TARGET, RING_TARGET_START, TARGET_LABELS,
    },
    ultra_modulation::{Modulation, ModulationConfig, ModulationFrame},
    AuditionEvent, DisplayState, EmbeddedHyacinth,
};
use hyacinth_dsp::{
    engines::{Engine, PARAMS},
    graph::QUANTUM,
};
use mirror_rack_modulation::{
    Offsets, Signals, ENGINE_TARGET_BASE, FM_INPUT_BASE, OSC_AUDIO, OUTPUT_AUDIO,
};
use nih_plug::prelude::NoteEvent;
use std::sync::atomic::Ordering;
use std::sync::Arc;

type Stereo = [f32; 2];
const LANES: usize = 3;
const MAX_PHASE_DISPLACEMENT: f32 = 0.0015;

#[cfg(test)]
#[path = "ultra_master_tests.rs"]
mod master_tests;
#[cfg(test)]
#[path = "ultra_rack_modulation_tests.rs"]
mod rack_modulation_tests;

/// The three native engines render on independent timestamped workers. A shared
/// delay aligns note-triggered modulation with the worker output, while the
/// short per-lane interpolators apply causal audio-rate phase displacement.
pub struct EmbeddedHyacinthUltra {
    controls: Arc<HyacinthUltraControls>,
    engines: [EmbeddedHyacinth; LANES],
    playing: [bool; LANES],
    phases: [PhaseDelay; LANES],
    input_alignment: [InputAlignment; LANES],
    feedback: [f32; LANES],
    settings: MixSettings,
    modulation: Modulation,
    modulation_config: ModulationConfig,
    engine_modulation_masks: [u32; LANES],
    engine_modulation_wait: usize,
    delayed_modulation: Box<[ModulationFrame]>,
    modulation_index: usize,
    filters: [StereoFilter; 2],
    prediction: surprise_dsp::Rack,
    prediction_active: bool,
    prediction_selected: [bool;2],
    sample_rate: f32,
    tempo: f32,
    latency: u32,
    level: f32,
    attack: f32,
    release: f32,
    master_display: Arc<DisplayState>,
    rack_signals: Signals,
}

impl EmbeddedHyacinthUltra {
    pub fn new(
        controls: Arc<HyacinthUltraControls>,
        displays: [Arc<DisplayState>; LANES],
        sample_rate: f32,
        offline: bool,
        max_buffer_size: u32,
    ) -> Option<Self> {
        let [a, b, c] = displays;
        let master_display = a.clone();
        let engine = |index: usize, display| {
            EmbeddedHyacinth::new(
                controls.engine(index).clone(),
                display,
                sample_rate,
                offline,
                max_buffer_size,
            )
        };
        let engines = [engine(0, a)?, engine(1, b)?, engine(2, c)?];
        let phases = std::array::from_fn(|_| PhaseDelay::new(sample_rate));
        let latency = engines[0].latency_samples() + phases[0].centre as u32;
        let coefficient = |seconds: f32| (-1.0 / (sample_rate * seconds)).exp();
        let prediction=surprise_dsp::Rack::with_maximum_block(sample_rate as f64,offline,max_buffer_size as usize,std::array::from_fn(|i|controls.filters[i].surprise.meter.clone()));
        Some(Self {
            prediction,
            prediction_active: false,
            prediction_selected: [false;2],
            settings: MixSettings::read(&controls),
            modulation_config: ModulationConfig::from_controls(&controls),
            controls,
            engines,
            playing: [false; LANES],
            phases,
            input_alignment: std::array::from_fn(|_|InputAlignment::default()),
            feedback: [0.0; LANES],
            modulation: Modulation::new(sample_rate),
            engine_modulation_masks: [0; LANES],
            engine_modulation_wait: 0,
            delayed_modulation: vec![ModulationFrame::default(); latency as usize+2048]
                .into_boxed_slice(),
            modulation_index: 0,
            filters: std::array::from_fn(|_| StereoFilter::new(sample_rate)),
            sample_rate,
            tempo: 120.0,
            latency,
            level: 0.0,
            attack: coefficient(0.005),
            release: coefficient(0.060),
            master_display,
            rack_signals: [0.0; mirror_rack_modulation::SOURCE_COUNT],
        })
    }

    pub fn latency_samples(&self) -> u32 {
        self.latency+self.quadrature_delay() as u32+self.prediction_latency() as u32
    }
    fn prediction_latency(&self)->usize{self.prediction.latency_samples_with_windows(self.controls.filters.each_ref().map(|f|f.spectral_kind()),self.controls.filters.each_ref().map(|f|f.spectral_window()),self.controls.filter_order.value()as u8)}
    pub fn reset_filter_learning(&mut self){self.prediction.clear();}
    fn quadrature_delay(&self)->usize{(0..LANES).filter(|&i|self.controls.oscillators[i].enabled.value()).map(|i|self.lane_intrinsic_delay(i)).max().unwrap_or(0)}
    fn lane_intrinsic_delay(&self,i:usize)->usize{let c=self.controls.engine(i);if c.engine.value()as usize==Engine::Quadrature as usize{((self.sample_rate*0.006)as usize).min(1023)+hyacinth_dsp::engines::QUADRATURE_CONVERTER_LATENCY}else{0}}


    pub fn fresh(&mut self) {self.reset();for engine in &mut self.engines {engine.queue_fresh();}}

    pub fn reset(&mut self) {
        for (engine, phase) in self.engines.iter_mut().zip(&mut self.phases) {
            engine.reset();
            phase.reset();
        }
        self.prediction.clear();
        for filter in &mut self.filters {
            filter.reset();
        }
        for delay in &mut self.input_alignment{*delay=InputAlignment::default();}
        self.feedback = [0.0; LANES];
        self.modulation.reset();
        self.engine_modulation_wait = 0;
        self.delayed_modulation.fill(ModulationFrame::default());
        self.modulation_index = 0;
        self.level = 0.0;
        self.rack_signals.fill(0.0);
        self.master_display
            .ultra_master_level
            .store(f32::NAN.to_bits(), Ordering::Relaxed);
    }

    pub fn begin_block(&mut self, tempo: f32) {
        self.tempo = if tempo.is_finite() && tempo > 0.0 {
            tempo
        } else {
            120.0
        };
        self.settings = MixSettings::read(&self.controls);
        self.modulation_config = ModulationConfig::from_controls(&self.controls);
        for (index, engine) in self.engines.iter_mut().enumerate() {
            let playing = self.settings.lanes[index].enabled;
            if self.playing[index] != playing {
                self.playing[index] = playing;
                self.phases[index].reset();
                self.feedback[index] = 0.0;
                engine.reset();
                if !playing {
                    self.modulation.clear_audition(index);
                }
            }
            if playing {
                let voice_amp =
                    self.modulation_config.voice_amps[index].filter(|_| !self.settings.bypass);
                engine.begin_block_with_audition(voice_amp, |event| match event {
                    AuditionEvent::Note { note, on } => self.modulation.audition(index, note, on),
                    AuditionEvent::Clear => self.modulation.clear_audition(index),
                });
            }
        }
    }

    /// The rack delivers notes at the frame where they enter the worker clock.
    pub fn event(&mut self, event: NoteEvent<()>) {
        self.modulation.handle(event);
        for (engine, playing) in self.engines.iter_mut().zip(self.playing) {
            if playing {
                engine.event(event);
            }
        }
    }

    pub fn frame(&mut self) -> Stereo {
        self.frame_with_modulation(&Offsets::default())
    }

    /// Cross-module offsets are transient and never alter stored parameters.
    pub fn uses_audio_input(&self)->bool{!self.settings.bypass && (0..LANES).any(|i|self.playing[i] && self.controls.engine(i).engine.value() as usize==Engine::Quadrature as usize && self.controls.engine(i).engines.quadrature.audio_input.value()>=0.5)}
    pub fn frame_with_modulation(&mut self, offsets: &Offsets) -> Stereo {self.frame_with_input([0.;2],offsets)}
    pub fn frame_with_input(&mut self,input:Stereo, offsets: &Offsets) -> Stereo {
        let rates = std::array::from_fn(|index| {
            if self.settings.bypass {
                0.0
            } else {
                offsets.get((LFO_RATE_TARGET_START + index) as u32)
            }
        });
        let modulation =
            self.modulation
                .frame_with_rates(&self.modulation_config, self.tempo, rates);
        // Engine controls belong on the source clock. Mixer gain, pan and
        // filters act on the already delayed audio below.
        self.modulate_engines(&modulation.sources, offsets);
        let extra=self.quadrature_delay();
        let delay=self.latency as usize+extra;
        let read=(self.modulation_index+self.delayed_modulation.len()-delay)%self.delayed_modulation.len();
        let mut applied=self.delayed_modulation[read];
        self.delayed_modulation[self.modulation_index]=modulation;
        self.modulation_index=(self.modulation_index+1)%self.delayed_modulation.len();

        if self.settings.bypass {
            applied = ModulationFrame::default();
        } else {
            for offset in offsets.iter() {
                let target = offset.target as usize;
                if (1..TARGET_LABELS.len()).contains(&target) {
                    applied.offsets[target] += offset.amount;
                }
            }
        }
        self.rack_signals.fill(0.0);
        // Public modulator taps use the same delayed frame that shapes the
        // audio below. Exporting the source-clock frame would lead the sound.
        self.rack_signals[..8].copy_from_slice(&applied.sources[..8]);
        self.rack_signals[mirror_rack_modulation::MACRO..mirror_rack_modulation::MACRO+4].copy_from_slice(&applied.sources[8..12]);
        self.rack_signals[mirror_rack_modulation::SEQ..mirror_rack_modulation::SEQ+2].copy_from_slice(&applied.sources[12..14]);
        let mut phase_displacement: [f32; LANES] = std::array::from_fn(|lane| {
            if self.settings.bypass {
                0.0
            } else {
                offsets.get(FM_INPUT_BASE + lane as u32)
            }
        });
        let mut ring_gain = [1.0_f32; LANES];
        if !self.settings.bypass {
            for (index, (source, target)) in FM_PAIRS.into_iter().enumerate() {
                if self.playing[source] && self.playing[target] {
                    let source_sample = self.feedback[source];
                    let depth = (self.settings.phase[index]
                        + applied.offsets[FM_TARGET_START + index])
                        .clamp(-1.0, 1.0);
                    phase_displacement[target] += depth * source_sample;
                    let depth = (self.settings.ring[index]
                        + applied.offsets[RING_TARGET_START + index])
                        .clamp(0.0, 1.0);
                    ring_gain[target] *= 1.0 + depth * (source_sample - 1.0);
                }
            }
        }

        let mut mix = [[0.0; 2]; 3];
        for (index, engine) in self.engines.iter_mut().enumerate() {
            if !self.playing[index] {
                continue;
            }
            let lane = self.settings.lanes[index];
            let raw = engine.frame_with_input(input);
            let c=self.controls.engine(index);
            let intrinsic=if c.engine.value()as usize==Engine::Quadrature as usize{((self.sample_rate*0.006)as usize).min(1023)+hyacinth_dsp::engines::QUADRATURE_CONVERTER_LATENCY}else{0};
            let own_delay=extra.saturating_sub(intrinsic);
            let raw=self.input_alignment[index].frame(raw,own_delay);
            let phased = self.phases[index].frame(raw, phase_displacement[index]);
            self.rack_signals[OSC_AUDIO + index] = finite((phased[0] + phased[1]) * 0.5);
            // Engine output levels leave mixer headroom. Map a quarter-scale
            // bipolar oscillator sample to full cross-modulation before clipping.
            self.feedback[index] = ((phased[0] + phased[1]) * 2.0).clamp(-1.0, 1.0);
            let level = applied.level(
                index,
                (lane.level + applied.offsets[index * 2 + 1]).clamp(0.0, 2.0),
            ) * ring_gain[index];
            let pan = (lane.pan + applied.offsets[index * 2 + 2]).clamp(-1.0, 1.0);
            let stereo_gain = [1.0 - pan.max(0.0), 1.0 + pan.min(0.0)];
            let route = if self.settings.bypass && !self.settings.filters.iter().any(|f|f.surprise) { 0 } else { lane.route };
            for channel in 0..2 {
                mix[route][channel] += phased[channel] * level * stereo_gain[channel];
            }
        }

        let [dry,a,b]=mix;
        let selected=self.settings.filters.map(|f|f.surprise);
        for i in 0..2 {if selected[i]!=self.prediction_selected[i]{self.filters[i].reset();}}self.prediction_selected=selected;
        let active=selected.iter().any(|s|*s);if active!=self.prediction_active{self.prediction.clear();self.prediction_active=active;}
        let combined=if active{let settings=std::array::from_fn(|i|{let f=self.settings.filters[i];let start=crate::ultra_controls::SPECTRAL_TARGET_START+i*36;let mut p=self.controls.filters[i].prediction_modulated(&applied.offsets[start..start+36]);if !f.enabled||self.settings.bypass{p.bypass();}p});let filters=&mut self.filters;let fs=self.sample_rate;let bypass=self.settings.bypass;let cfg=self.settings.filters;self.prediction.frame([dry,a,b],[0,1,2],self.settings.filter_order as u8,selected,settings,|i,x|{let c=cfg[i];if !c.enabled||bypass{return x;}let cutoff=(c.cutoff*(applied.offsets[FILTER_TARGET_START+i*2].clamp(-1.,1.)*5.).exp2()).clamp(10.,fs*0.45);let resonance=(c.resonance+applied.offsets[FILTER_TARGET_START+i*2+1]).clamp(0.,1.);filters[i].frame(x,cutoff,resonance,c.kind)})}else{
        let filtered = match self.settings.filter_order {
            1 => {
                let a = self.filter(0, a, &applied);
                self.filter(1, add(a, b), &applied)
            }
            2 => {
                let b = self.filter(1, b, &applied);
                self.filter(0, add(a, b), &applied)
            }
            _ => add(self.filter(0, a, &applied), self.filter(1, b, &applied)),
        };
        add(dry,filtered)};
        let master = applied.level(
            LANES,
            (self.settings.master + applied.offsets[MASTER_TARGET]).clamp(0.0, 2.0),
        );
        self.master_display
            .ultra_master_level
            .store(master.to_bits(), Ordering::Relaxed);
        let result = combined.map(|x| finite(x * master));
        self.rack_signals[OUTPUT_AUDIO] = finite((result[0] + result[1]) * 0.5);
        let peak = result[0].abs().max(result[1].abs()).min(1.0);
        let coefficient = if peak > self.level {
            self.attack
        } else {
            self.release
        };
        self.level = peak + coefficient * (self.level - peak);
        if self.level < 1e-20 {
            self.level = 0.0;
        }
        result
    }

    pub fn rack_signals(&self) -> Signals {
        self.rack_signals
    }

    fn modulate_engines(&mut self, sources: &[f32], external: &Offsets) {
        let mut masks = if self.settings.bypass {
            [0; LANES]
        } else {
            self.modulation_config.engine_masks()
        };
        let mut external_offsets = [[0.0; PARAMS]; LANES];
        if !self.settings.bypass {
            for offset in external.iter() {
                let Some(encoded) = offset.target.checked_sub(ENGINE_TARGET_BASE) else {
                    continue;
                };
                let Some((lane, engine, parameter)) = decode_engine_target(encoded as usize) else {
                    continue;
                };
                if self.playing[lane]
                    && engine
                        == Engine::from_index(self.controls.engine(lane).engine.value() as usize)
                {
                    masks[lane] |= 1 << parameter;
                    external_offsets[lane][parameter] += offset.amount;
                }
            }
        }
        for (index, mask) in masks.iter_mut().enumerate() {
            if !self.playing[index] {
                *mask = 0;
            }
        }
        if masks == [0; LANES] && self.engine_modulation_masks == [0; LANES] {
            return;
        }
        if masks == self.engine_modulation_masks && self.engine_modulation_wait > 0 {
            self.engine_modulation_wait -= 1;
            return;
        }
        let frame = (masks != [0; LANES]).then(|| self.modulation_config.engine_frame(sources));
        for (index, (engine, mask)) in self.engines.iter_mut().zip(masks).enumerate() {
            if mask != 0 || self.engine_modulation_masks[index] != 0 {
                let mut offsets = frame
                    .as_ref()
                    .filter(|frame| frame.masks[index] != 0)
                    .map_or([0.0; PARAMS], |frame| frame.offsets[index]);
                for (offset, external) in offsets.iter_mut().zip(external_offsets[index]) {
                    *offset += external;
                }
                let output_envelope = frame
                    .as_ref()
                    .and_then(|frame| frame.output_envelopes[index]);
                if engine.set_parameter_modulation(offsets, mask, output_envelope) {
                    self.engine_modulation_masks[index] = mask;
                }
            }
        }
        let interval = (QUANTUM as f32 * self.sample_rate / 48_000.0).ceil() as usize;
        self.engine_modulation_wait = interval.max(QUANTUM) - 1;
    }

    fn filter(&mut self, index: usize, input: Stereo, modulation: &ModulationFrame) -> Stereo {
        let settings = self.settings.filters[index];
        if !settings.enabled || self.settings.bypass {
            return input;
        }
        let cutoff_mod = modulation.offsets[FILTER_TARGET_START + index * 2].clamp(-1.0, 1.0);
        let resonance_mod = modulation.offsets[FILTER_TARGET_START + index * 2 + 1];
        // Frequency modulation is measured in octaves so that depth sounds
        // consistent on both low and high cutoff settings.
        let cutoff =
            (settings.cutoff * (cutoff_mod * 5.0).exp2()).clamp(10.0, self.sample_rate * 0.45);
        let resonance = (settings.resonance + resonance_mod).clamp(0.0, 1.0);
        self.filters[index].frame(input, cutoff, resonance, settings.kind)
    }

    pub fn level_tap(&self) -> f32 {
        self.level
    }

    pub fn underrun_count(&self) -> u64 {
        self.engines
            .iter()
            .map(EmbeddedHyacinth::underrun_count)
            .sum()
    }
}

#[derive(Clone, Copy)]
struct LaneSettings {
    enabled: bool,
    level: f32,
    pan: f32,
    route: usize,
}

#[derive(Clone, Copy)]
struct FilterSettings {
    surprise:bool,
    enabled: bool,
    kind: i32,
    cutoff: f32,
    resonance: f32,
}

struct MixSettings {
    lanes: [LaneSettings; LANES],
    filters: [FilterSettings; 2],
    filter_order: i32,
    phase: [f32; 6],
    ring: [f32; 6],
    master: f32,
    bypass: bool,
}

impl MixSettings {
    fn read(controls: &HyacinthUltraControls) -> Self {
        Self {
            lanes: std::array::from_fn(|i| {
                let lane = &controls.oscillators[i];
                LaneSettings {
                    enabled: lane.enabled.value(),
                    level: lane.level.value(),
                    pan: lane.pan.value(),
                    route: lane.route.value() as usize,
                }
            }),
            filters: std::array::from_fn(|i| {
                let filter = &controls.filters[i];
                FilterSettings {
                    surprise:filter.surprise_mode.value()||filter.thermal_mode.value()||filter.gravity_mode.value()||filter.temporal_mode.value(),
                    enabled: filter.enabled.value(),
                    kind: filter.kind.value(),
                    cutoff: filter.cutoff.value(),
                    resonance: filter.resonance.value(),
                }
            }),
            filter_order: controls.filter_order.value(),
            phase: std::array::from_fn(|i| controls.fm[i].depth.value()),
            ring: std::array::from_fn(|i| controls.ring[i].depth.value()),
            master: controls.master.value(),
            bypass: controls.bypass.value(),
        }
    }
}

fn add(a: Stereo, b: Stereo) -> Stereo {
    [a[0] + b[0], a[1] + b[1]]
}

fn finite(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(-32.0, 32.0)
    } else {
        0.0
    }
}

struct PhaseDelay {
    audio: Box<[Stereo]>,
    cursor: usize,
    centre: usize,
    excursion: f32,
}

impl PhaseDelay {
    fn new(sample_rate: f32) -> Self {
        let excursion = MAX_PHASE_DISPLACEMENT * sample_rate;
        let centre = excursion.ceil() as usize + 3;
        Self {
            audio: vec![[0.0; 2]; centre + excursion.ceil() as usize + 3].into_boxed_slice(),
            cursor: 0,
            centre,
            excursion,
        }
    }

    fn reset(&mut self) {
        self.audio.fill([0.0; 2]);
        self.cursor = 0;
    }

    fn frame(&mut self, input: Stereo, displacement: f32) -> Stereo {
        self.audio[self.cursor] = input;
        let result = if displacement == 0.0 {
            self.at(self.cursor as isize - self.centre as isize)
        } else {
            let shift = displacement.clamp(-1.0, 1.0) * self.excursion;
            let position = (self.cursor as isize - self.centre as isize) as f32 + shift;
            let index = position.floor() as isize;
            let amount = position - index as f32;
            let [a, b, c, d] = [
                self.at(index - 1),
                self.at(index),
                self.at(index + 1),
                self.at(index + 2),
            ];
            std::array::from_fn(|i| {
                let slope = (c[i] - a[i]) * 0.5;
                let curve = a[i] - 2.5 * b[i] + 2.0 * c[i] - 0.5 * d[i];
                let cubic = (d[i] - a[i]) * 0.5 + 1.5 * (b[i] - c[i]);
                b[i] + amount * (slope + amount * (curve + amount * cubic))
            })
        };
        self.cursor = (self.cursor + 1) % self.audio.len();
        result
    }

    fn at(&self, i: isize) -> Stereo {
        self.audio[i.rem_euclid(self.audio.len() as isize) as usize]
    }
}

struct StereoFilter {
    sample_rate: f64,
    cutoff: f32,
    resonance: f32,
    coefficients: [f64; 4],
    band_memory: [f64; 2],
    low_memory: [f64; 2],
}

impl StereoFilter {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.into(),
            cutoff: -1.0,
            resonance: -1.0,
            coefficients: [0.0; 4],
            band_memory: [0.0; 2],
            low_memory: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.band_memory = [0.0; 2];
        self.low_memory = [0.0; 2];
    }

    fn frame(&mut self, input: Stereo, cutoff: f32, resonance: f32, kind: i32) -> Stereo {
        // Topology-preserving state-variable filter; the pole and damping
        // updates are stable even under sample-rate envelope or LFO changes.
        if cutoff != self.cutoff || resonance != self.resonance {
            self.cutoff = cutoff;
            self.resonance = resonance;
            let g = (std::f64::consts::PI * f64::from(cutoff) / self.sample_rate).tan();
            let k = 2.0 - 1.94 * f64::from(resonance);
            let a1 = 1.0 / (1.0 + g * (g + k));
            self.coefficients = [a1, g * a1, g * g * a1, k];
        }
        let [a1, a2, a3, k] = self.coefficients;
        std::array::from_fn(|i| {
            let x = f64::from(input[i]);
            let delta = x - self.low_memory[i];
            let band = a1 * self.band_memory[i] + a2 * delta;
            let low = self.low_memory[i] + a2 * self.band_memory[i] + a3 * delta;
            self.band_memory[i] = 2.0 * band - self.band_memory[i];
            self.low_memory[i] = 2.0 * low - self.low_memory[i];
            let high = x - k * band - low;
            (match kind {
                1 => high,
                2 => band,
                3 => high + low,
                _ => low,
            }) as f32
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Controls;
    use hyacinth_dsp::engines::Engine;
    use nih_plug::prelude::*;

    const SAMPLE_RATE: f32 = 48_000.0;

    fn note() -> NoteEvent<()> {
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 0.83,
        }
    }

    fn set<T: Param>(parameter: &T, value: T::Plain) {
        // The caller owns the parameter and works outside the audio callback.
        unsafe {
            parameter
                .as_ptr()
                .set_normalized_value(parameter.preview_normalized(value));
        }
    }

    fn ultra(controls: Arc<HyacinthUltraControls>) -> EmbeddedHyacinthUltra {
        EmbeddedHyacinthUltra::new(
            controls,
            std::array::from_fn(|_| Arc::default()),
            SAMPLE_RATE,
            true,
            256,
        )
        .unwrap()
    }

    #[test]
    fn legacy_lane_keeps_its_signal_and_reported_note_timing() {
        let mut reference = EmbeddedHyacinth::new(
            Arc::<Controls>::default(),
            Arc::default(),
            SAMPLE_RATE,
            true,
            256,
        )
        .unwrap();
        let controls: Arc<HyacinthUltraControls> = Arc::default();
        set(&controls.engine(0).engine, Engine::Memory as i32);
        let mut ultra = ultra(controls);
        let extra_delay = (ultra.latency_samples() - reference.latency_samples()) as usize;
        let mut baseline = Vec::new();
        let mut changed = false;
        reference.reset();
        reference.begin_block();
        ultra.begin_block(120.0);
        for i in 0_usize..1800 {
            if i == 37 {
                reference.event(note());
                ultra.event(note());
            }
            baseline.push(reference.frame());
            let sample = ultra.frame();
            if let Some(old) = i.checked_sub(extra_delay) {
                assert_eq!(sample, baseline[old]);
                changed |= sample != [0.0; 2];
            } else {
                assert_eq!(sample, [0.0; 2]);
            }
        }
        assert!(changed);
        assert_eq!(ultra.underrun_count(), 0);
    }

    fn render(mode: Option<(usize, bool)>) -> Vec<Stereo> {
        let controls = Arc::<HyacinthUltraControls>::default();
        for (index, engine) in [Engine::Memory, Engine::Tube, Engine::Garden]
            .into_iter()
            .enumerate()
        {
            set(&controls.oscillators[index].enabled, true);
            set(&controls.engine(index).engine, engine as i32);
            set(&controls.engine(index).voices, 1);
        }
        if let Some((index, ring)) = mode {
            if ring {
                set(&controls.ring[index].depth, 1.0);
            } else {
                set(&controls.fm[index].depth, 1.0);
            }
        }
        let mut rack = ultra(controls);
        let mut frames = Vec::new();
        for i in 0..2700 {
            if i % 128 == 0 {
                rack.begin_block(120.0);
            }
            if i == 11 {
                rack.event(note());
            }
            frames.push(rack.frame());
        }
        assert_eq!(rack.underrun_count(), 0);
        assert!(frames.iter().flatten().all(|sample| sample.is_finite()));
        frames
    }

    #[test]
    fn every_directed_phase_and_ring_route_changes_native_engine_audio() {
        let original = render(None);
        for ring in [false, true] {
            for direction in 0..FM_PAIRS.len() {
                let output = render(Some((direction, ring)));
                let difference = original
                    .iter()
                    .zip(output)
                    .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
                    .fold(0.0_f32, f32::max);
                assert!(
                    difference > 1e-5,
                    "ring={ring} route={direction}: {difference}"
                );
            }
        }
    }

    #[test]
    fn fractional_phase_controls_generate_real_sidebands() {
        let mut interpolation = PhaseDelay::new(SAMPLE_RATE);
        let mut carrier = 0.0;
        let mut sideband = 0.0;
        for i in 0..48_000 {
            let t = i as f32 / SAMPLE_RATE;
            let angle = std::f32::consts::TAU * t;
            let tone = (angle * 440.0).sin();
            let shifted = interpolation.frame([tone; 2], (angle * 120.0).sin() * 0.35);
            carrier += shifted[0] * (angle * 440.0).cos();
            sideband += shifted[0] * (angle * 560.0).cos();
        }
        assert!(
            (sideband / carrier).abs() > 0.1,
            "the carrier must develop sidebands"
        );
    }

    #[test]
    fn stereo_filters_separate_high_and_low_without_crossfeed() {
        let mut low = StereoFilter::new(SAMPLE_RATE);
        let mut high = StereoFilter::new(SAMPLE_RATE);
        let mut low_energy = 0.0;
        let mut high_energy = 0.0;
        for i in 0..4800 {
            let input = [
                (std::f32::consts::TAU * 6000.0 * i as f32 / SAMPLE_RATE).sin(),
                0.0,
            ];
            let a = low.frame(input, 1000.0, 0.0, 0);
            let b = high.frame(input, 1000.0, 0.0, 1);
            low_energy += a[0] * a[0];
            high_energy += b[0] * b[0];
            assert_eq!([a[1], b[1]], [0.0; 2]);
        }
        assert!(high_energy > low_energy * 200.0);
    }

    #[test]
    fn learning_curiosity_route_changes_a_held_note_and_removal_restores_base() {
        use crate::ultra_controls::engine_target;

        let controls = Arc::<HyacinthUltraControls>::default();
        let lane = controls.engine(0);
        set(&lane.engines.learning.lag, 0.1);
        set(&controls.envelopes[0].attack, 0.0);
        set(&controls.envelopes[0].decay, 0.0);
        set(&controls.envelopes[0].sustain, 1.0);
        let route = &controls.routes[0];
        set(&route.source, 1);
        set(
            &route.engine_target,
            engine_target(0, Engine::Learning, 3).unwrap() as i32,
        );
        set(&route.amount, 0.9);

        let mut rack = ultra(controls.clone());
        const CLEAR: usize = 16_384;
        let mut audio = Vec::new();
        for frame in 0..80_000 {
            if frame == CLEAR {
                set(&route.engine_target, 0);
            }
            if frame % 128 == 0 {
                rack.begin_block(120.0);
            }
            if frame == 17 {
                rack.event(NoteEvent::NoteOn {
                    timing: 0,
                    voice_id: None,
                    channel: 0,
                    note: 69,
                    velocity: 0.83,
                });
            }
            audio.push(rack.frame()[0]);
        }

        let harmonic = |window: &[f32], multiple: f64| {
            let mut amplitude = [0.0_f64; 2];
            for (index, &sample) in window.iter().enumerate() {
                let phase = std::f64::consts::TAU * index as f64 / f64::from(SAMPLE_RATE);
                let (sine, cosine) = (phase * 440.0 * multiple).sin_cos();
                amplitude[0] += f64::from(sample) * cosine;
                amplitude[1] += f64::from(sample) * sine;
            }
            amplitude[0].hypot(amplitude[1])
        };
        let overtone_ratio = |window| harmonic(window, 3.0) / harmonic(window, 1.0);
        // Exactly 44 MIDI cycles gives a clean comparison of the learned
        // overtone and the original sine after a route is removed.
        let routed = overtone_ratio(&audio[10_000..14_800]);
        let cleared = overtone_ratio(&audio[73_000..77_800]);
        assert!(routed > 0.2, "routed overtone ratio: {routed}");
        assert!(cleared < 0.005, "cleared overtone ratio: {cleared}");
        assert_eq!(lane.engines.learning.curiosity.value(), 0.0);
        assert_eq!(rack.underrun_count(), 0);
    }

    #[test]
    fn learning_output_db_uses_an_amplitude_attack_sustain_and_release() {
        use crate::ultra_controls::engine_target;

        const ON: usize = 6_400;
        const OFF: usize = 22_400;
        let render = |amount: f32| {
            let controls = Arc::<HyacinthUltraControls>::default();
            let engine = controls.engine(0);
            set(&engine.engine, Engine::Learning as i32);
            set(&engine.running, true);
            set(&controls.envelopes[0].attack, 0.080);
            set(&controls.envelopes[0].decay, 0.100);
            set(&controls.envelopes[0].sustain, 0.50);
            set(&controls.envelopes[0].release, 0.150);
            let route = &controls.routes[0];
            set(&route.source, 1);
            set(
                &route.engine_target,
                engine_target(0, Engine::Learning, 12).unwrap() as i32,
            );
            set(&route.amount, amount);

            let mut rack = ultra(controls.clone());
            let latency = rack.latency_samples() as usize;
            let mut audio = Vec::new();
            for frame in 0..34_000 {
                if frame % 128 == 0 {
                    rack.begin_block(120.0);
                }
                if frame == ON {
                    rack.event(NoteEvent::NoteOn {
                        timing: 0,
                        voice_id: None,
                        channel: 0,
                        note: 69,
                        velocity: 0.8,
                    });
                }
                if frame == OFF {
                    rack.event(NoteEvent::NoteOff {
                        timing: 0,
                        voice_id: None,
                        channel: 0,
                        note: 69,
                        velocity: 0.0,
                    });
                }
                audio.push(rack.frame()[0]);
            }
            assert_eq!(rack.underrun_count(), 0);
            assert_eq!(engine.engines.learning.level.value(), -18.0);
            (audio, latency)
        };

        let (plain, delay) = render(0.0);
        let (shaped, _) = render(1.0);
        let (partial, _) = render(0.5);
        let rms = |signal: &[f32], begin: usize, count: usize| {
            (signal[begin + delay..begin + delay + count]
                .iter()
                .map(|x| f64::from(*x) * f64::from(*x))
                .sum::<f64>()
                / count as f64)
                .sqrt()
        };
        let base = rms(&plain, ON + 11_000, 1_200);
        let idle = rms(&shaped, ON - 1_800, 1_200) / base;
        let attack = rms(&shaped, ON + 450, 800) / base;
        let sustain = rms(&shaped, ON + 11_000, 1_200) / base;
        let half_depth = rms(&partial, ON + 11_000, 1_200) / base;
        let release = rms(&shaped, OFF + 3_400, 1_200) / base;
        let finished = rms(&shaped, OFF + 9_200, 1_200) / base;
        assert!((0.020..0.050).contains(&idle), "native dB floor: {idle}");
        assert!(attack > idle * 5.0 && attack < sustain, "attack: {attack}");
        assert!((1.95..2.05).contains(&sustain), "sustain: {sustain}");
        assert!(
            (1.69..1.80).contains(&half_depth),
            "half depth: {half_depth}"
        );
        assert!(
            release < sustain * 0.70 && release > idle * 5.0,
            "release: {release}"
        );
        assert!(
            (finished - idle).abs() < 0.01,
            "completed release: {finished}"
        );
    }

    #[test]
    fn midi_output_envelope_reaches_the_patchboard_front_engine() {
        use crate::{board_store, ultra_controls::engine_target};

        let controls = Arc::<HyacinthUltraControls>::default();
        let lane = controls.engine(0);
        set(&lane.engine, Engine::Learning as i32);
        lane.board
            .replace(Some(board_store::from_current(
                lane,
                Engine::Learning,
                None,
            )))
            .unwrap();
        set(&controls.envelopes[0].attack, 0.0);
        set(&controls.envelopes[0].decay, 0.0);
        set(&controls.envelopes[0].sustain, 1.0);
        set(&controls.envelopes[0].release, 0.12);
        let route = &controls.routes[0];
        set(&route.source, 1);
        set(
            &route.engine_target,
            engine_target(0, Engine::Learning, 12).unwrap() as i32,
        );
        set(&route.amount, 1.0);

        let mut rack = ultra(controls);
        let delay = rack.latency_samples() as usize;
        let mut audio = Vec::new();
        const OFF: usize = 4_800;
        for frame in 0..(OFF + delay + 9_000) {
            if frame % 128 == 0 {
                rack.begin_block(120.0);
            }
            if frame == 17 {
                rack.event(note());
            }
            if frame == OFF {
                rack.event(NoteEvent::NoteOff {
                    timing: 0,
                    voice_id: None,
                    channel: 0,
                    note: 60,
                    velocity: 0.0,
                });
            }
            audio.push(rack.frame()[0]);
        }
        let release = OFF + delay;
        assert!(audio[release + 2_000..release + 3_000]
            .iter()
            .any(|sample| sample.abs() > 0.01));
        assert!(audio[release + 7_000..]
            .iter()
            .all(|sample| sample.abs() < 1e-8));
        assert_eq!(rack.underrun_count(), 0);
    }
}

struct InputAlignment{data:Box<[[f32;2];2048]>,at:usize}
impl Default for InputAlignment{fn default()->Self{Self{data:Box::new([[0.;2];2048]),at:0}}}
impl InputAlignment{fn frame(&mut self,x:Stereo,delay:usize)->Stereo{self.data[self.at]=x;let y=self.data[(self.at+2048-delay.min(2047))%2048];self.at=(self.at+1)%2048;y}}
