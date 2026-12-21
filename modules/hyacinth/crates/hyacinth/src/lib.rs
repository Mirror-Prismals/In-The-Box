// Format boundary: GPL VST3 bindings are opt-in and must not enter CLAP,
// AU/AUv3, WAM or standalone artifacts. Keep the shared DSP/UI unchanged.
#[cfg(all(feature = "vst3", feature = "clap"))]
compile_error!("Build one format at a time: use --no-default-features --features clap for CLAP");
mod board_store;
mod editor;
mod engine_controls;
mod engine_ui;
mod knob_activity;
mod factory;
mod patch_library;
mod patchboard;
mod worker;
use hyacinth_dsp::engines::{amp_envelope::VoiceAmpConfig, Action, Engine, Patch};
use std::sync::RwLock;
mod ui;
mod knob_interaction;
use hyacinth_dsp::{Params as DspParams, Renderer, Snapshot};
use nih_plug::prelude::*;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc,
};
#[derive(Params)]
pub struct Controls {
    #[persist = "modular_patch_v1"]
    pub board: board_store::BoardStore,
    #[id = "engine"]
    pub engine: IntParam,
    #[nested]
    pub engines: engine_controls::EngineControls,
    #[persist = "engine_seeds"]
    pub seeds: RwLock<Vec<[u32; 4]>>,
    #[persist = "kick_pattern"]
    pub rhythm: RwLock<[u8; 16]>,
    #[id = "rate_lock"]
    pub rate_lock: BoolParam,
    #[id = "running"]
    pub running: BoolParam,
    #[id = "voices"]
    pub voices: IntParam,
    #[id = "free_note"]
    pub free_note: IntParam,
    #[id = "sustain"]
    pub sustain: BoolParam,
    #[id = "rate"]
    pub rate: FloatParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "yield"]
    pub yield_resistance: FloatParam,
    #[id = "coupling"]
    pub coupling: FloatParam,
    #[id = "recovery"]
    pub recovery: FloatParam,
    #[id = "loss"]
    pub loss: FloatParam,
    #[id = "level"]
    pub level: FloatParam,
}
fn linear(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
}
fn log(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(
        name,
        default,
        FloatRange::Skewed {
            min,
            max,
            factor: FloatRange::skew_factor(-2.),
        },
    )
}
impl Default for Controls {
    fn default() -> Self {
        Self::with_engine(Engine::Memory)
    }
}
impl Controls {
    fn with_engine(engine: Engine) -> Self {
        Self {
            board: Default::default(),
            engine: IntParam::new(
                "Engine",
                engine as i32,
                IntRange::Linear {
                    min: 0,
                    max: hyacinth_dsp::engines::ENGINE_COUNT as i32 - 1,
                },
            ),
            engines: Default::default(),
            seeds: RwLock::new(
                (0..hyacinth_dsp::engines::ENGINE_COUNT)
                    .map(|i| Patch::new(Engine::from_index(i)).seed)
                    .collect(),
            ),
            rhythm: RwLock::new([2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]),
            rate_lock: BoolParam::new("Rate lock", false),
            running: BoolParam::new("Free oscillator", false),
            voices: IntParam::new("Voices",8,IntRange::Linear{min:0,max:16}),
            free_note: IntParam::new("Free note",60,IntRange::Linear{min:12,max:108}),
            sustain: BoolParam::new("Sustain motor", true),
            rate: log("Material rate", 180., 20., 1200.).with_unit(" / s"),
            drive: linear("Excitation", 0.46, 0., 1.),
            yield_resistance: linear("Yield resistance", 0.42, 0., 1.),
            coupling: linear("Coupling", 0.58, 0., 1.),
            recovery: linear("Recovery", 0., 0., 1.),
            loss: log("Damping", 0.018, 0.004, 0.12),
            level: linear("Output level", 0.18, 0., 0.4),
        }
    }

    fn dsp(&self) -> DspParams {
        DspParams {
            running: self.running.value(),
            sustain: self.sustain.value(),
            rate: self.rate.value() as f64,
            drive: self.drive.value() as f64,
            yield_resistance: self.yield_resistance.value() as f64,
            coupling: self.coupling.value() as f64,
            recovery: self.recovery.value() as f64,
            loss: self.loss.value() as f64,
            level: self.level.value() as f64,
        }
    }
    fn floats(&self) -> [&FloatParam; 7] {
        [
            &self.rate,
            &self.drive,
            &self.yield_resistance,
            &self.coupling,
            &self.recovery,
            &self.loss,
            &self.level,
        ]
    }
}
/// A bounded seqlock read keeps audio independent of GUI timing. No mutexes,
/// allocations or equilibrium solves are used to publish the visual state.
pub struct DisplayState {
    pub open: AtomicBool,
    pub bus: RwLock<Option<Arc<worker::Bus>>>,
    pub actions: AtomicU32,
    pub engine_actions: crossbeam_queue::ArrayQueue<(Engine, Action)>,
    pub(crate) ultra_master_level: AtomicU32,
    sequence: AtomicU64,
    values: [AtomicU32; 151],
    frames: AtomicU64,
    flags: AtomicU32,
}
impl Default for DisplayState {
    fn default() -> Self {
        Self {
            open: AtomicBool::new(false),
            bus: RwLock::new(None),
            actions: AtomicU32::new(0),
            engine_actions: crossbeam_queue::ArrayQueue::new(256),
            ultra_master_level: AtomicU32::new(f32::NAN.to_bits()),
            sequence: AtomicU64::new(0),
            values: std::array::from_fn(|_| AtomicU32::new(0)),
            frames: AtomicU64::new(0),
            flags: AtomicU32::new(0),
        }
    }
}
impl DisplayState {
    pub(crate) fn engine_modulation_value(&self, engine: Engine, index: usize) -> Option<f32> {
        let bus = self.bus.try_read().ok()?;
        bus.as_ref()?.engine_modulation_value(engine, index)
    }

    fn publish(&self, s: Snapshot) {
        self.sequence.fetch_add(1, Ordering::AcqRel);
        let iter =
            s.x.into_iter()
                .chain(s.rest)
                .chain(s.hard)
                .chain([s.peak, s.energy, s.coupling]);
        for (dst, v) in self.values.iter().zip(iter) {
            dst.store((v as f32).to_bits(), Ordering::Relaxed);
        }
        for i in 0..128 {
            self.values[23 + i].store(
                s.scope[(s.scope_pos + i) % 128].to_bits(),
                Ordering::Relaxed,
            );
        }
        self.frames.store(s.frames, Ordering::Relaxed);
        self.flags.store(
            (s.fault as u32) | ((s.running as u32) << 1),
            Ordering::Relaxed,
        );
        self.sequence.fetch_add(1, Ordering::Release);
    }
    fn read(&self, previous: &mut Snapshot) {
        if let Ok(bus) = self.bus.try_read() {
            if let Some(bus) = bus.as_ref() {
                if let Ok(m) = bus.memory.try_lock() {
                    if let Some(s) = *m {
                        *previous = s;
                        return;
                    }
                }
            }
        }
        let before = self.sequence.load(Ordering::Acquire);
        if before & 1 != 0 {
            return;
        }
        let a: [f32; 151] =
            std::array::from_fn(|i| f32::from_bits(self.values[i].load(Ordering::Relaxed)));
        let flags = self.flags.load(Ordering::Relaxed);
        let frames = self.frames.load(Ordering::Relaxed);
        std::sync::atomic::fence(Ordering::Acquire);
        if self.sequence.load(Ordering::Relaxed) != before {
            return;
        }
        previous.x = std::array::from_fn(|i| a[i] as f64);
        previous.rest = std::array::from_fn(|i| a[6 + i] as f64);
        previous.hard = std::array::from_fn(|i| a[13 + i] as f64);
        previous.peak = a[20] as f64;
        previous.energy = a[21] as f64;
        previous.coupling = a[22] as f64;
        previous.scope = std::array::from_fn(|i| a[23 + i]);
        previous.scope_pos = 0;
        previous.frames = frames;
        previous.fault = flags & 1 != 0;
        previous.running = flags & 2 != 0;
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuditionEvent {
    Note { note: u8, on: bool },
    Clear,
}

pub struct Hyacinth {
    controls: Arc<Controls>,
    display: Arc<DisplayState>,
    dsp: Renderer,
    worker: Option<worker::Worker>,
    settings: Option<worker::Settings>,
    epoch: u64,
    offline: bool,
    note_owners: [u32; 128],
    piano_note_counts: [u16; 128],
    board_notes: [u16; 128],
}
impl Default for Hyacinth {
    fn default() -> Self {
        let mut dsp = Renderer::new(48000.);
        let display = Arc::new(DisplayState::default());
        display.publish(dsp.snapshot());
        Self {
            controls: Arc::new(Controls::default()),
            display,
            dsp,
            worker: None,
            settings: None,
            epoch: 0,
            offline: false,
            note_owners: [0; 128],
            piano_note_counts: [0; 128],
            board_notes: [0; 128],
        }
    }
}
#[cfg(feature = "embedded")]
mod embedded;
#[cfg(feature = "embedded")]
pub use embedded::{EmbeddedHyacinth, EmbeddedHyacinthPanel, LATENCY_SAMPLES};
#[cfg(feature = "embedded")]
mod ultra_controls;
#[cfg(feature = "embedded")]
mod ultra_editor;
#[cfg(feature = "embedded")]
mod ultra_mod_drag;
#[cfg(feature = "embedded")]
mod ultra_modulation;
#[cfg(feature = "embedded")]
mod ultra_presets;
#[cfg(feature = "embedded")]
mod ultra_runtime;
#[cfg(feature = "embedded")]
pub use ultra_controls::{restore_legacy_defaults, UltraControls};
#[cfg(feature = "embedded")]
pub use ultra_editor::EmbeddedHyacinthUltraPanel;
#[cfg(feature = "embedded")]
pub use ultra_runtime::EmbeddedHyacinthUltra;

impl Plugin for Hyacinth {
    const NAME: &'static str = "Hyacinth";
    const VENDOR: &'static str = "Mira";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: None,
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> {
        self.controls.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::TrackEditor::new(
            self.controls.clone(),
            self.display.clone(),
        )))
    }
    fn filter_state(state: &mut PluginState) {
        state.params.entry("voices".into()).or_insert(nih_plug::wrapper::state::ParamValue::I32(0));
        // Loading an older saved session into a modular instance returns to the original signal path.
        state
            .fields
            .entry("modular_patch_v1".to_string())
            .or_insert_with(|| "null".to_string());
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        c: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        if !c.sample_rate.is_finite() || c.sample_rate < 1000. || c.sample_rate > 1536000. {
            return false;
        }
        self.offline = c.process_mode == ProcessMode::Offline;
        self.worker = Some(worker::Worker::with_board(
            c.sample_rate as f64,
            self.controls.board.clone(),
        ));
        self.board_notes.fill(0);
        self.worker
            .as_ref()
            .unwrap()
            .bus
            .realtime
            .store(!self.offline, Ordering::Relaxed);
        *self.display.bus.write().unwrap() = Some(self.worker.as_ref().unwrap().bus.clone());
        self.settings = None;
        self.note_owners.fill(0);
        self.piano_note_counts.fill(0);
        context.set_latency_samples(1024);
        self.dsp = Renderer::new(c.sample_rate as f64);
        self.dsp.configure(self.controls.dsp());
        self.display.publish(self.dsp.snapshot());
        true
    }
    // Host resets may occur on play/seek. Material memory is explicitly erased
    // by Reset Material, not by ordinary host transport operations.
    fn reset(&mut self) {
        self.dsp.clear_filters();
        if let Some(w) = &self.worker {
            w.bus.action(Action::TransportReset);
        }
    }
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.begin_processing(None, None, |_| {});
        while let Some(event) = context.next_event() {
            self.handle_event(event, None);
        }
        let Some(worker) = &self.worker else {
            return ProcessStatus::KeepAlive;
        };
        for mut frame in buffer.iter_samples() {
            let out = loop {
                match worker.bus.audio.pop() {
                    Some((epoch, _, x)) if epoch == self.epoch => break x,
                    Some(_) => continue,
                    None if self.offline => {
                        std::thread::yield_now();
                        continue;
                    }
                    None => {
                        worker.bus.underruns.fetch_add(1, Ordering::Relaxed);
                        break [0.; 2];
                    }
                }
            };
            if frame.len() == 1 {
                *frame.get_mut(0).unwrap() = (out[0] + out[1]) * 0.5;
            } else {
                *frame.get_mut(0).unwrap() = out[0];
                *frame.get_mut(1).unwrap() = out[1];
            }
        }
        ProcessStatus::KeepAlive
    }
}
impl Hyacinth {
    fn begin_processing(
        &mut self,
        position: Option<u64>,
        voice_amp: Option<VoiceAmpConfig>,
        mut audition: impl FnMut(AuditionEvent),
    ) {
        let e = Engine::from_index(self.controls.engine.value() as usize);
        // Seed copying never waits for the editor.
        let seed = self
            .controls
            .seeds
            .try_read()
            .ok()
            .map(|s| s.get(e as usize).copied().unwrap_or(Patch::new(e).seed))
            .unwrap_or_else(|| {
                self.settings
                    .map(|s| s.patch.seed)
                    .unwrap_or(Patch::new(e).seed)
            });
        if self.settings.map(|s| s.engine != e).unwrap_or(false) {
            self.epoch += 1;
        }
        let s = worker::Settings {
            rate_lock: self.controls.rate_lock.value(),
            voices: self.controls.voices.value() as usize,
            voice_amp: voice_amp.filter(|amp| amp.engine == e),
            free_note: Some(self.controls.free_note.value() as u8),
            engine: e,
            patch: self.controls.engines.patch(e, seed),
            running: self.controls.running.value(),
            material: self.controls.dsp(),
            epoch: self.epoch,
            rhythm: self
                .controls
                .rhythm
                .try_read()
                .ok()
                .map(|p| *p)
                .unwrap_or([2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0]),
        };
        let Some(worker) = &self.worker else {
            return;
        };
        if self.settings != Some(s) {
            let command = match position {
                Some(frame) => worker::Command::ConfigureAt(s, frame),
                None => worker::Command::Configure(s),
            };
            if worker.bus.commands.push(command).is_ok() {
                if self.settings.is_some_and(|previous| previous.engine != e) {
                    audition(AuditionEvent::Clear);
                }
                self.settings = Some(s);
            }
        }
        let front_action = |action| match position {
            Some(frame) => worker::Command::Timed(e, action, frame),
            None => worker::Command::Action(action),
        };
        let actions = self.display.actions.swap(0, Ordering::AcqRel);
        if actions & 128 != 0 && worker.bus.commands.push(front_action(Action::Reset)).is_ok() {
            audition(AuditionEvent::Clear);
        }
        if actions & 64 != 0 {
            let _ = worker.bus.commands.push(front_action(Action::Quiet));
        }
        for i in 0..6 {
            if actions & (1 << i) != 0 {
                let _ = worker.bus.commands.push(front_action(Action::Trigger(i as f64)));
            }
        }
        while let Some((engine, action)) = self.display.engine_actions.pop() {
            let accepted = worker
                .bus
                .commands
                .push(worker::Command::Timed(engine, action, position.unwrap_or(0)))
                .is_ok();
            if accepted && engine == e && self.settings.is_some_and(|settings| settings.engine == e) {
                match action {
                    Action::Note(note, on, velocity) => {
                        audition(AuditionEvent::Note { note, on: on && velocity > 0. });
                    }
                    Action::Reset | Action::TransportReset => audition(AuditionEvent::Clear),
                    _ => {}
                }
            }
        }
    }

    fn handle_event(&mut self, event: NoteEvent<()>, position: Option<u64>) {
        let Some(worker) = &self.worker else {
            return;
        };
        let e = Engine::from_index(self.controls.engine.value() as usize);
        let board_active = self.controls.board.active(e);
        match event {
            NoteEvent::NoteOn {
                timing,
                note,
                velocity,
                ..
            } if velocity > 0. && note < 128 => {
                let n = note as usize;
                if board_active {
                    if worker
                        .bus
                        .commands
                        .push(worker::Command::TimedBoard(
                            Action::Note(note, true, velocity as f64),
                            position.unwrap_or(u64::from(timing)),
                        ))
                        .is_ok()
                    {
                        self.board_notes[n] = self.board_notes[n].saturating_add(1);
                    }
                    return;
                }
                if worker
                    .bus
                    .commands
                    .push(worker::Command::Timed(
                        e,
                        Action::Note(note, true, f64::from(velocity)),
                        position.unwrap_or(u64::from(timing)),
                    ))
                    .is_ok()
                {
                    self.note_owners[n] |= 1 << e as usize;
                    if e == Engine::Piano {
                        self.piano_note_counts[n] = self.piano_note_counts[n].saturating_add(1);
                    }
                }
            }
            NoteEvent::NoteOff { timing, note, .. }
            | NoteEvent::NoteOn { timing, note, .. }
                if note < 128 =>
            {
                let n = note as usize;
                if self.board_notes[n] > 0
                    && worker
                        .bus
                        .commands
                        .push(worker::Command::TimedBoard(
                            Action::Note(note, false, 0.),
                            position.unwrap_or(u64::from(timing)),
                        ))
                        .is_ok()
                {
                    self.board_notes[n] -= 1;
                }
                let owners = self.note_owners[n];
                for i in 0..hyacinth_dsp::engines::ENGINE_COUNT {
                    if owners & (1 << i) != 0
                        && worker
                            .bus
                            .commands
                            .push(worker::Command::Timed(
                                Engine::from_index(i),
                                Action::Note(note, false, 0.),
                                position.unwrap_or(u64::from(timing)),
                            ))
                            .is_ok()
                    {
                        if i == Engine::Piano as usize {
                            self.piano_note_counts[n] =
                                self.piano_note_counts[n].saturating_sub(1);
                            if self.piano_note_counts[n] > 0 {
                                continue;
                            }
                        }
                        self.note_owners[n] &= !(1 << i);
                    }
                }
            }
            NoteEvent::MidiCC {
                timing,
                cc: 64,
                value,
                ..
            } => {
                if board_active {
                    let _ = worker
                        .bus
                        .commands
                        .push(worker::Command::BoardPedal(value >= 0.5, position.unwrap_or(u64::from(timing))));
                    if value >= 0.5 {
                        return;
                    }
                }
                let _ = worker.bus.commands.push(worker::Command::Timed(
                    e,
                    Action::MidiPedal(value >= 0.5),
                    position.unwrap_or(u64::from(timing)),
                ));
            }
            NoteEvent::MidiCC {
                timing,
                cc: 120 | 123,
                ..
            } => {
                let timestamp = position.unwrap_or(u64::from(timing));
                let _ = worker.bus.commands.push(worker::Command::TimedReset(timestamp));
                self.note_owners.fill(0);
                self.piano_note_counts.fill(0);
                self.board_notes.fill(0);
            }
            _ => {}
        }
    }
}
#[cfg(feature = "vst3")]
impl Vst3Plugin for Hyacinth {
    const VST3_CLASS_ID: [u8; 16] = *b"MiraHyacinth0001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}
#[cfg(feature = "vst3")]
nih_export_vst3!(Hyacinth);
#[cfg(test)]
mod integration_tests {
    use super::*;
    #[test]
    fn standard_instrument_has_no_chord_routing_or_midi_output() {
        assert_eq!(Hyacinth::MIDI_OUTPUT, MidiConfig::None);
        let controls = Controls::default();
        assert!(controls.param_map().iter().all(|(id, _, _)| !id.starts_with("chord_")));
    }
    #[test]
    fn all_host_parameter_ids_are_unique_and_seeds_patterns_persist() {
        let c = Controls::default();
        let ids = c.param_map();
        let unique: std::collections::HashSet<_> = ids.iter().map(|x| x.0.clone()).collect();
        assert_eq!(ids.len(), unique.len());
        assert!(ids.len() > 90);
        c.seeds.write().unwrap()[5] = [1, 2, 3, 4];
        c.rhythm.write().unwrap()[7] = 2;
        let state = c.serialize_fields();
        let restored = Controls::default();
        restored.deserialize_fields(&state);
        assert_eq!(restored.seeds.read().unwrap()[5], [1, 2, 3, 4]);
        assert_eq!(restored.rhythm.read().unwrap()[7], 2);
    }
    #[test]
    fn plugin_worker_routes_all_engines_and_retains_short_midi_notes() {
        let w = worker::Worker::new(48000.);
        for i in 0..hyacinth_dsp::engines::ENGINE_COUNT {
            let e = Engine::from_index(i);
            let settings = worker::Settings {
                rate_lock: false,
                voices: 0,
                voice_amp: None,
                free_note: None,
                engine: e,
                patch: Patch::new(e),
                running: true,
                material: DspParams {
                    running: true,
                    ..DspParams::default()
                },
                epoch: i as u64 + 1,
                rhythm: [2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0],
            };
            w.bus
                .commands
                .push(worker::Command::Configure(settings))
                .ok()
                .unwrap();
            w.bus.action(Action::Reset);
            if e == Engine::Chain {
                w.bus.action(Action::Hold(false));
            }
            w.bus
                .commands
                .push(worker::Command::Timed(e, Action::Note(48, true, 1.), 3))
                .ok()
                .unwrap();
            w.bus
                .commands
                .push(worker::Command::Timed(e, Action::Note(48, false, 0.), 30))
                .ok()
                .unwrap();
            if !matches!(e, Engine::Chain | Engine::Snow) {
                w.bus.action(Action::Trigger(1.));
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let mut count = 0;
            let mut energy = 0.;
            while count < 48000 {
                if let Some((epoch, _, x)) = w.bus.audio.pop() {
                    if epoch == settings.epoch {
                        assert!(x.iter().all(|x| x.is_finite()));
                        energy += x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>();
                        count += 1;
                    }
                } else {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "{} worker stopped",
                        e.name()
                    );
                    std::thread::yield_now();
                }
            }
            assert!(energy > 1e-12, "{} was silent", e.name());
        }
    }
    #[test]
    fn graph_session_and_legacy_parameter_banks_round_trip() {
        let c = Controls::default();
        for i in 0..hyacinth_dsp::engines::ENGINE_COUNT {
            let patch = board_store::from_current(&c, Engine::from_index(i), None);
            patch
                .validate()
                .expect("every original front panel must convert to a slot");
        }
        let mut graph = hyacinth_dsp::graph::factory_graphs().pop().unwrap();
        graph.slots[0].x = Some(0.12);
        graph.slots[0].y = Some(0.21);
        c.board.replace(Some(graph.clone())).unwrap();
        let restored = Controls::default();
        restored.deserialize_fields(&c.serialize_fields());
        assert_eq!(restored.board.snapshot(), Some(graph.clone()));
        let mut partial = graph;
        partial.slots[0].params.truncate(2);
        restored.board.replace(Some(partial)).unwrap();
        let fixed = restored.board.snapshot().unwrap();
        assert_eq!(
            fixed.slots[0].params.len(),
            hyacinth_dsp::graph::specs(fixed.slots[0].engine).len()
        );
    }
    #[test]
    fn graph_worker_midi_face_automation_and_routing_reach_output() {
        use hyacinth_dsp::graph::*;
        let controls = Controls::default();
        let mut graph = board_store::from_current(&controls, Engine::Memory, None);
        graph.slots[0].gain = 1.;
        graph.slots[0].params[0] = 0.;
        graph.slots[0].params[7] = 0.;
        let mut piano = Slot::new(1, Engine::Piano as usize);
        piano.output = false;
        graph.slots.push(piano);
        graph.routes.push(Route {
            from: 1,
            to: 0,
            kind: RouteKind::Audio,
            source: Signal::Left,
            param: 0,
            amount: 1.,
            feedback: false,
        });
        // The existing unipolar Drive control now operates Piano volume.
        graph.faces.push(Face {
            index: 2,
            name: "Strings".into(),
            value: 0.,
            targets: vec![Mapping {
                slot: 1,
                param: 7,
                min: 0.,
                max: 1.,
            }],
        });
        controls.board.replace(Some(graph)).unwrap();
        let worker = worker::Worker::with_board(48000., controls.board.clone());
        let mut settings = worker::Settings {
            rate_lock: false,
            voices: 0,
            voice_amp: None,
                free_note: None,
            engine: Engine::Memory,
            patch: Patch::new(Engine::Memory),
            running: true,
            material: DspParams {
                running: true,
                sustain: false,
                level: 0.,
                drive: 0.,
                ..DspParams::default()
            },
            epoch: 1,
            rhythm: [0; 16],
        };
        let push = |cmd| worker.bus.commands.push(cmd).ok().unwrap();
        let read = |epoch, count| {
            let mut taken = 0;
            let mut sum = 0f64;
            let limit = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while taken < count {
                if let Some((stamp, _, v)) = worker.bus.audio.pop() {
                    if stamp == epoch {
                        assert_eq!(v[0], v[1]);
                        sum += f64::from(v[0]).powi(2);
                        taken += 1;
                    }
                } else {
                    assert!(std::time::Instant::now() < limit);
                    std::thread::yield_now();
                }
            }
            sum
        };
        push(worker::Command::Configure(settings));
        push(worker::Command::TimedBoard(Action::Note(60, true, 0.9), 20));
        assert_eq!(read(1, 4096), 0.);
        settings.epoch = 2;
        settings.material.drive = 1.;
        push(worker::Command::Configure(settings));
        assert!(
            read(2, 8192) > 0.001,
            "a live held note should sound in both outputs through the cable"
        );
        settings.epoch = 3;
        settings.material.drive = 0.;
        push(worker::Command::Configure(settings));
        push(worker::Command::TimedBoard(Action::Note(60, false, 0.), 0));
        read(3, 24000);
        assert!(read(3, 4096) < 0.00001);
    }
}

#[cfg(feature = "clap")]
impl ClapPlugin for Hyacinth {
    const CLAP_ID: &'static str = "net.prismals.hyacinth";
    const CLAP_DESCRIPTION: Option<&'static str> = None;
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = Some("https://prismals.net");
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer];
}
#[cfg(feature = "clap")]
nih_export_clap!(Hyacinth);
