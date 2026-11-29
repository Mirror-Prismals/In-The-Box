use crate::{
    chain_order::{self, Order},
    real_summer::{RealSummerAudio, RealSummerControls, RealSummerMeters, StereoDelay},
    starried::{StarriedAudio, StarriedControls, StarriedDisplay},
};
use color_distortion_ultra::{EmbeddedMode, EmbeddedUltra, EmbeddedUltraDisplay, UltraControls};
use hyacinth::{
    DisplayState as HyacinthDisplay, EmbeddedHyacinthUltra, UltraControls as HyacinthControls,
};
use nih_plug::prelude::*;
use std::{collections::VecDeque, sync::Arc};

pub const SLOT_COUNT: usize = 5;
pub const ULTRA_COUNT: usize = 2;
pub const HYACINTH_SLOT: usize = 2;
pub const SUMMER_SLOT: usize = 3;
pub const STARRIED_SLOT: usize = 4;
const MIDI_SLOTS: usize = 3;

#[derive(Params)]
pub struct Rack {
    #[nested(group = "Cross-module modulation")]
    pub links: Arc<crate::rack_modulation::Connections>,
    #[id = "bypass"]
    pub bypass: BoolParam,
    #[id = "load1"]
    load_first: BoolParam,
    #[id = "load2"]
    load_second: BoolParam,
    #[id = "loadh"]
    load_hyacinth: BoolParam,
    #[id = "loadrs"]
    load_summer: BoolParam,
    #[id = "loadstar"]
    load_starried: BoolParam,
    #[id = "module_order"]
    order: IntParam,
    #[nested(id_prefix = "u1", group = "Color Distortion Ultra 1")]
    first: Arc<UltraControls>,
    #[nested(id_prefix = "u2", group = "Color Distortion Ultra 2")]
    second: Arc<UltraControls>,
    #[nested(id_prefix = "h1", group = "Hyacinth Ultra")]
    hyacinth: Arc<HyacinthControls>,
    #[nested(id_prefix = "rs", group = "Real Summer")]
    summer: Arc<RealSummerControls>,
    #[nested(id_prefix = "star", group = "Starried")]
    starried: Arc<StarriedControls>,
    displays: [Arc<EmbeddedUltraDisplay>; ULTRA_COUNT],
    hyacinth_display: [Arc<HyacinthDisplay>; 3],
    summer_meters: Arc<RealSummerMeters>,
    starried_display: Arc<StarriedDisplay>,
}

impl Rack {
    pub fn new(mode: EmbeddedMode) -> Self {
        Self {
            links: Arc::default(),
            bypass: BoolParam::new("Bypass", false).make_bypass(),
            load_first: BoolParam::new("Load Ultra 1", true).non_automatable(),
            load_second: BoolParam::new("Load Ultra 2", false).non_automatable(),
            load_hyacinth: BoolParam::new("Load Hyacinth Ultra", false).non_automatable(),
            load_summer: BoolParam::new("Load Real Summer", false).non_automatable(),
            load_starried: BoolParam::new("Load Starried", false).non_automatable(),
            order: IntParam::new(
                "Module order",
                0,
                IntRange::Linear {
                    min: 0,
                    max: chain_order::LAST_ORDER,
                },
            )
            .hide(),
            first: EmbeddedUltra::rack_controls_for(mode),
            second: EmbeddedUltra::rack_controls_for(mode),
            hyacinth: Arc::default(),
            summer: Arc::default(),
            starried: Arc::default(),
            displays: std::array::from_fn(|_| Arc::default()),
            hyacinth_display: std::array::from_fn(|_| Arc::default()),
            summer_meters: Arc::default(),
            starried_display: Arc::default(),
        }
    }

    fn load_param(&self, index: usize) -> &BoolParam {
        [
            &self.load_first,
            &self.load_second,
            &self.load_hyacinth,
            &self.load_summer,
            &self.load_starried,
        ][index]
    }

    pub fn enabled(&self, index: usize) -> bool {
        self.load_param(index).value()
    }

    pub fn set_enabled(&self, index: usize, enabled: bool, context: &dyn GuiContext) {
        if !enabled && self.enabled(index) {
            self.links.invalidate(index, context);
        }
        let param = self.load_param(index);
        let setter = ParamSetter::new(context);
        setter.begin_set_parameter(param);
        setter.set_parameter(param, enabled);
        setter.end_set_parameter(param);
    }

    pub fn order(&self) -> Order {
        chain_order::decode(self.order.value())
    }

    pub fn swap_positions(&self, first: usize, second: usize, context: &dyn GuiContext) {
        let mut order = self.order();
        order.swap(first, second);
        self.set_order(order, context);
    }

    pub fn move_position(&self, from: usize, to: usize, context: &dyn GuiContext) {
        let mut order = self.order();
        if from < to {
            order[from..=to].rotate_left(1);
        } else {
            order[to..=from].rotate_right(1);
        }
        self.set_order(order, context);
    }

    fn set_order(&self, order: Order, context: &dyn GuiContext) {
        let rank = chain_order::encode(order);
        if rank != self.order.value() {
            let setter = ParamSetter::new(context);
            setter.begin_set_parameter(&self.order);
            setter.set_parameter(&self.order, rank);
            setter.end_set_parameter(&self.order);
        }
    }

    pub fn slot_controls(&self, index: usize) -> Arc<UltraControls> {
        [&self.first, &self.second][index].clone()
    }

    pub fn slot_display(&self, index: usize) -> Arc<EmbeddedUltraDisplay> {
        self.displays[index].clone()
    }

    pub fn hyacinth_controls(&self) -> Arc<HyacinthControls> {
        self.hyacinth.clone()
    }

    pub fn hyacinth_display(&self) -> [Arc<HyacinthDisplay>; 3] {
        self.hyacinth_display.clone()
    }

    pub fn real_summer_controls(&self) -> Arc<RealSummerControls> {
        self.summer.clone()
    }

    pub fn real_summer_meters(&self) -> Arc<RealSummerMeters> {
        self.summer_meters.clone()
    }

    pub fn starried_controls(&self) -> Arc<StarriedControls> {
        self.starried.clone()
    }

    pub fn starried_display(&self) -> Arc<StarriedDisplay> {
        self.starried_display.clone()
    }
}

struct MidiDelay {
    samples: usize,
    pending: VecDeque<(u64, NoteEvent<()>)>,
}

impl MidiDelay {
    fn new() -> Self {
        Self {
            samples: 0,
            pending: VecDeque::with_capacity(8192),
        }
    }

    fn set_delay(&mut self, samples: usize, clock: u64) {
        if self.samples != samples {
            let shift = samples as i64 - self.samples as i64;
            for (due, _) in &mut self.pending {
                *due = due.saturating_add_signed(shift).max(clock);
            }
            self.samples = samples;
        }
    }

    fn push(&mut self, clock: u64, event: NoteEvent<()>) -> Option<NoteEvent<()>> {
        // Under an unusually dense MIDI burst, process the oldest event early
        // to keep both note transitions and callback memory usage bounded.
        let overflow = if self.pending.len() == self.pending.capacity() {
            self.pending.pop_front().map(|(_, event)| event)
        } else {
            None
        };
        self.pending.push_back((clock + self.samples as u64, event));
        overflow
    }

    fn take_due(&mut self, clock: u64) -> Option<NoteEvent<()>> {
        if self.pending.front().is_some_and(|(due, _)| *due <= clock) {
            self.pending.pop_front().map(|(_, event)| event)
        } else {
            None
        }
    }
}

pub struct RackAudio {
    links: crate::rack_modulation::Runtime,
    ultras: [EmbeddedUltra; ULTRA_COUNT],
    hyacinth: EmbeddedHyacinthUltra,
    hyacinth_through: StereoDelay,
    summer: RealSummerAudio,
    starried: Option<StarriedAudio>,
    bypass_delay: StereoDelay,
    enabled: [bool; SLOT_COUNT],
    order: Order,
    upstream_midi: [MidiDelay; MIDI_SLOTS],
    clock: u64,
    delay_samples: usize,
    tail_samples: u32,
    has_instruments: bool,
}

impl RackAudio {
    pub fn new(rack: &Rack, config: &BufferConfig) -> Option<Self> {
        let module = |index| {
            EmbeddedUltra::new(
                rack.slot_controls(index),
                rack.slot_display(index),
                config.sample_rate,
            )
        };
        let hyacinth = EmbeddedHyacinthUltra::new(
            rack.hyacinth_controls(),
            rack.hyacinth_display(),
            config.sample_rate,
            config.process_mode == ProcessMode::Offline,
            config.max_buffer_size,
        )?;
        let hyacinth_delay = hyacinth.latency_samples() as usize;
        let summer = RealSummerAudio::new(
            rack.real_summer_controls(),
            rack.real_summer_meters(),
            config.sample_rate,
        );
        let starried = StarriedAudio::new(
            rack.starried_controls(),
            rack.starried_display(),
            config.sample_rate,
        );
        let max_delay =
            hyacinth_delay + summer.latency() + starried.as_ref().map_or(0, StarriedAudio::latency);
        Some(Self {
            links: Default::default(),
            ultras: [module(0)?, module(1)?],
            hyacinth,
            hyacinth_through: StereoDelay::new(hyacinth_delay),
            summer,
            starried,
            bypass_delay: StereoDelay::new(max_delay),
            enabled: [false; SLOT_COUNT],
            order: chain_order::DEFAULT_ORDER,
            upstream_midi: std::array::from_fn(|_| MidiDelay::new()),
            clock: 0,
            delay_samples: 0,
            tail_samples: 0,
            has_instruments: false,
        })
    }

    fn stage_latency(&self, index: usize) -> usize {
        match index {
            HYACINTH_SLOT => self.hyacinth.latency_samples() as usize,
            SUMMER_SLOT => self.summer.latency(),
            STARRIED_SLOT => self.starried.as_ref().map_or(0, StarriedAudio::latency),
            _ => 0,
        }
    }

    pub fn latency_samples(&self, rack: &Rack) -> u32 {
        [HYACINTH_SLOT, SUMMER_SLOT, STARRIED_SLOT]
            .into_iter()
            .filter(|&index| rack.enabled(index))
            .map(|index| self.stage_latency(index) as u32)
            .sum()
    }

    pub fn block_latency(&self) -> u32 {
        self.delay_samples as u32
    }

    pub fn reset(&mut self) {
        self.links.reset();
        for module in &mut self.ultras {
            module.reset();
        }
        self.hyacinth.reset();
        self.hyacinth_through.reset();
        self.summer.reset();
        if let Some(starried) = &mut self.starried {
            starried.reset();
        }
        self.bypass_delay.reset();
        for stage in &mut self.upstream_midi {
            stage.pending.clear();
        }
        self.clock = 0;
    }

    pub fn begin_block(&mut self, rack: &Rack, tempo: f32) {
        let enabled = std::array::from_fn(|index| {
            rack.enabled(index) && (index != STARRIED_SLOT || self.starried.is_some())
        });
        let order = rack.order();
        if self.enabled != enabled || self.order != order {
            let mut before = 0;
            for index in order.into_iter().filter(|&index| enabled[index]) {
                if let Some(midi) = self.upstream_midi.get_mut(index) {
                    midi.set_delay(before, self.clock);
                }
                before += self.stage_latency(index);
            }
            if self.delay_samples != before {
                self.bypass_delay.reset();
                self.delay_samples = before;
            }
            self.order = order;
            self.has_instruments = enabled[..MIDI_SLOTS].contains(&true);
            self.tail_samples = if enabled[SUMMER_SLOT] {
                self.summer.tail_samples()
            } else {
                0
            };
            if let Some(starried) = self.starried.as_ref().filter(|_| enabled[STARRIED_SLOT]) {
                self.tail_samples = self.tail_samples.saturating_add(starried.tail_samples());
            }
        }
        for (index, module) in self.ultras.iter_mut().enumerate() {
            if enabled[index] != self.enabled[index] {
                module.reset();
                self.upstream_midi[index].pending.clear();
            }
            if enabled[index] {
                module.begin_span(tempo);
            }
        }
        if enabled[HYACINTH_SLOT] != self.enabled[HYACINTH_SLOT] {
            self.hyacinth.reset();
            self.hyacinth_through.reset();
            self.upstream_midi[HYACINTH_SLOT].pending.clear();
        }
        if enabled[HYACINTH_SLOT] {
            self.hyacinth.begin_block(tempo);
        }
        if enabled[SUMMER_SLOT] != self.enabled[SUMMER_SLOT] {
            self.summer.reset();
        }
        if enabled[SUMMER_SLOT] {
            self.summer.begin_block();
        }
        if let Some(starried) = &mut self.starried {
            if enabled[STARRIED_SLOT] != self.enabled[STARRIED_SLOT] {
                starried.reset();
            }
            if enabled[STARRIED_SLOT] {
                starried.begin_block();
            }
        }
        self.enabled = enabled;
        self.links.prepare(&rack.links, enabled);
    }

    fn deliver(&mut self, index: usize, event: NoteEvent<()>) {
        match index {
            HYACINTH_SLOT => self.hyacinth.event(event),
            _ => self.ultras[index].event(event),
        }
    }

    pub fn event(&mut self, event: NoteEvent<()>) {
        for index in 0..MIDI_SLOTS {
            if self.enabled[index] {
                if let Some(overflow) = self.upstream_midi[index].push(self.clock, event) {
                    self.deliver(index, overflow);
                }
            }
        }
    }

    pub fn frame(&mut self, input: [f32; 2], bypass: bool) -> [f32; 2] {
        let offsets = self.links.offsets();
        let mut signals = [[0.; mirror_rack_modulation::SOURCE_COUNT]; SLOT_COUNT];
        let mut wet = input;
        for index in self.order {
            if !self.enabled[index] {
                continue;
            }
            if index < MIDI_SLOTS {
                while let Some(event) = self.upstream_midi[index].take_due(self.clock) {
                    self.deliver(index, event);
                }
            }
            wet = match index {
                HYACINTH_SLOT => {
                    let through = self.hyacinth_through.frame(wet);
                    let instrument = self.hyacinth.frame_with_modulation(&offsets[index]);
                    signals[index] = self.hyacinth.rack_signals();
                    [through[0] + instrument[0], through[1] + instrument[1]]
                }
                SUMMER_SLOT => {
                    let audio = self.summer.frame_with_modulation(wet, &offsets[index]);
                    signals[index] = self.summer.rack_signals(); audio
                },
                STARRIED_SLOT => {
                    let module = self.starried.as_mut().unwrap();
                    let audio = module.frame_with_modulation(wet, &offsets[index]);
                    signals[index] = module.rack_signals(); audio
                },
                _ => {
                    let audio = self.ultras[index].frame_with_modulation(wet, &offsets[index]);
                    signals[index] = self.ultras[index].rack_signals(); audio
                },
            };
        }
        self.links.publish(signals);
        self.clock += 1;
        let dry = self.bypass_delay.frame_at(input, self.delay_samples);
        if bypass {
            dry
        } else {
            wet
        }
    }

    pub fn end_block(&mut self) -> ProcessStatus {
        for (index, module) in self.ultras.iter_mut().enumerate() {
            if self.enabled[index] {
                module.end_span();
            }
        }
        if self.enabled[SUMMER_SLOT] {
            self.summer.end_block();
        }
        if let Some(starried) = self
            .starried
            .as_mut()
            .filter(|_| self.enabled[STARRIED_SLOT])
        {
            starried.end_block();
        }
        if self.has_instruments {
            ProcessStatus::KeepAlive
        } else if self.tail_samples > 0 {
            ProcessStatus::Tail(self.tail_samples)
        } else {
            ProcessStatus::Normal
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline_config() -> BufferConfig {
        BufferConfig {
            sample_rate: 48_000.0,
            min_buffer_size: None,
            max_buffer_size: 256,
            process_mode: ProcessMode::Offline,
        }
    }

    fn set_bool(param: &BoolParam, value: bool) {
        // The rack owns this parameter until the test completes.
        unsafe {
            param
                .as_ptr()
                .set_normalized_value(f32::from(u8::from(value)))
        };
    }

    #[test]
    fn rack_registers_unique_host_parameter_ids_and_one_host_bypass() {
        let rack = Rack::new(EmbeddedMode::Instrument);
        let mut ids = std::collections::HashSet::new();
        let mut bypasses = 0;
        for (id, param, _) in rack.param_map() {
            assert!(ids.insert(id));
            if unsafe { param.flags() }.contains(ParamFlags::BYPASS) {
                bypasses += 1;
            }
        }
        assert!(ids.iter().any(|id| id.starts_with("u1_")));
        assert!(ids.iter().any(|id| id.starts_with("u2_")));
        assert!(ids.iter().any(|id| id.starts_with("h1_")));
        assert!(ids.iter().any(|id| id.starts_with("rs_")));
        assert_eq!(bypasses, 1);
    }

    #[test]
    fn hyacinth_ultra_keeps_every_original_rack_parameter_and_persisted_field() {
        let original = hyacinth::Controls::default();
        let rack = Rack::new(EmbeddedMode::Instrument);
        let rack_ids: std::collections::HashSet<_> =
            rack.param_map().into_iter().map(|(id, _, _)| id).collect();
        for (id, _, _) in original.param_map() {
            assert!(rack_ids.contains(&format!("h1_{id}")), "missing {id}");
        }
        let fields = rack.serialize_fields();
        for (key, value) in original.serialize_fields() {
            assert_eq!(fields.get(&format!("h1_{key}")), Some(&value));
        }
    }

    #[test]
    fn real_summer_adds_its_insert_delay_to_hyacinth_and_host_bypass() {
        let rack = Rack::new(EmbeddedMode::Effect);
        let mut audio = RackAudio::new(&rack, &offline_config()).unwrap();
        set_bool(&rack.load_hyacinth, true);
        set_bool(&rack.load_summer, true);
        let delay = audio.latency_samples(&rack);
        assert_eq!(
            delay,
            audio.hyacinth.latency_samples() + audio.summer.latency() as u32
        );
        audio.begin_block(&rack, 120.0);
        let dry = [0.75, -0.5];
        assert_eq!(audio.frame(dry, true), [0.0; 2]);
        for _ in 1..delay {
            assert_eq!(audio.frame([0.0; 2], true), [0.0; 2]);
        }
        assert_eq!(audio.frame([0.0; 2], true), dry);
    }

    #[test]
    fn layering_preserves_bypass_alignment_and_reset_clears_the_delay() {
        let rack = Rack::new(EmbeddedMode::Effect);
        let mut audio = RackAudio::new(&rack, &offline_config()).unwrap();
        audio.begin_block(&rack, 120.0);
        let marker = [0.25, -0.125];
        assert_eq!(audio.latency_samples(&rack), 0);
        assert_eq!(audio.frame(marker, true), marker);
        audio.end_block();

        set_bool(&rack.load_hyacinth, true);
        audio.begin_block(&rack, 120.0);
        let latency = audio.latency_samples(&rack);
        assert_eq!(latency, audio.hyacinth.latency_samples());
        assert!(latency >= hyacinth::LATENCY_SAMPLES);
        assert_eq!(audio.frame(marker, true), [0.0; 2]);
        for _ in 1..latency {
            assert_eq!(audio.frame([0.0; 2], true), [0.0; 2]);
        }
        assert_eq!(audio.frame([0.0; 2], true), marker);
        audio.frame(marker, true);
        audio.end_block();
        audio.reset();
        audio.begin_block(&rack, 120.0);
        for _ in 0..=latency {
            assert_eq!(audio.frame([0.0; 2], true), [0.0; 2]);
        }
        audio.end_block();
    }

    #[test]
    fn delayed_midi_stays_in_order_after_moving_an_insert() {
        let mut midi = MidiDelay::new();
        let event = |note| NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note,
            velocity: 0.9,
        };
        midi.set_delay(30, 0);
        assert!(midi.push(10, event(60)).is_none());
        assert!(midi.push(12, event(62)).is_none());
        assert!(midi.take_due(29).is_none());
        midi.set_delay(10, 29);
        assert!(matches!(
            midi.take_due(29),
            Some(NoteEvent::NoteOn { note: 60, .. })
        ));
        assert!(matches!(
            midi.take_due(29),
            Some(NoteEvent::NoteOn { note: 62, .. })
        ));
        assert!(midi.take_due(29).is_none());
    }

    #[test]
    fn starried_and_summer_follow_the_saved_signal_order() {
        fn render(reverse: bool) -> (Vec<[f32; 2]>, u32) {
            let rack = Rack::new(EmbeddedMode::Effect);
            set_bool(&rack.load_first, false);
            set_bool(&rack.load_summer, true);
            set_bool(&rack.load_starried, true);
            if reverse {
                let mut order = rack.order();
                order.swap(SUMMER_SLOT, STARRIED_SLOT);
                unsafe {
                    rack.order.as_ptr().set_normalized_value(
                        rack.order.preview_normalized(chain_order::encode(order)),
                    );
                }
            }
            let config = offline_config();
            let mut rack_audio = RackAudio::new(&rack, &config).unwrap();
            let mut summer = RealSummerAudio::new(
                rack.real_summer_controls(),
                Arc::default(),
                config.sample_rate,
            );
            let mut starried =
                StarriedAudio::new(rack.starried_controls(), Arc::default(), config.sample_rate)
                    .unwrap();
            let delay = rack_audio.latency_samples(&rack);
            assert_eq!(delay as usize, summer.latency() + starried.latency());
            let mut output = Vec::new();
            for block in 0..24 {
                rack_audio.begin_block(&rack, 120.0);
                summer.begin_block();
                starried.begin_block();
                for index in 0..256 {
                    let phase = (block * 256 + index) as f32 * 0.043;
                    let input = [0.8 * phase.sin(), 0.7 * (phase * 1.37).cos()];
                    let expected = if reverse {
                        summer.frame(starried.frame(input))
                    } else {
                        starried.frame(summer.frame(input))
                    };
                    let actual = rack_audio.frame(input, false);
                    assert_eq!(actual, expected);
                    output.push(actual);
                }
                assert!(matches!(rack_audio.end_block(), ProcessStatus::Tail(_)));
                starried.end_block();
                summer.end_block();
            }
            (output, delay)
        }

        let (forward, latency) = render(false);
        let (reverse, reverse_latency) = render(true);
        assert_eq!(latency, reverse_latency);
        assert!(forward
            .iter()
            .zip(reverse)
            .any(|(a, b)| (a[0] - b[0]).abs() > 0.001));
    }
}
