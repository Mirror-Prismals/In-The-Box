//! Render-ahead worker. No allocation, locks, model rebuilds or waits in realtime
//! process(). Commands and samples use bounded lock-free queues.
use crate::board_store::{plain_values, BoardStore};
use crossbeam_queue::ArrayQueue;
use hyacinth_dsp::graph::{self, GraphRenderer};
use hyacinth_dsp::{
    engines::{amp_envelope::VoiceAmpConfig, Action, Engine, Patch, Rack, View, PARAMS},
    Params,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::thread::JoinHandle;
#[derive(Clone, Copy, PartialEq)]
pub struct Settings {
    pub rate_lock: bool,
    pub engine: Engine,
    pub voices: usize,
    pub voice_amp: Option<VoiceAmpConfig>,
    pub free_note: Option<u8>,
    pub patch: Patch,
    pub running: bool,
    pub material: Params,
    pub epoch: u64,
    pub rhythm: [u8; 16],
}

impl Settings {
    fn front_voice_limit(&self) -> usize {
        // A timing-only rack envelope must not turn an engine's native
        // polyphony (0) into one externally allocated voice.
        self.voices.max(usize::from(self.voice_amp.is_some_and(|amp| amp.parameter.is_some())))
    }
}

/// Envelope sums for one native output control (linear amplitude or dB).
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct EngineOutputEnvelope {
    pub parameter: usize,
    pub positive_depth: f32,
    pub positive_signal: f32,
    pub negative_signal: f32,
}

impl EngineOutputEnvelope {
    fn output_value(self, base: f64, minimum: f64, maximum: f64) -> f64 {
        if minimum < 0.0 {
            return self.output_db(base, minimum, maximum);
        }
        let depth = f64::from(self.positive_depth);
        let baseline = base * (1.0 - depth.min(1.0));
        let peak = (base + depth * maximum).min(maximum);
        let positive = if depth > 0.0 {
            (peak - baseline) * f64::from(self.positive_signal) / depth
        } else { 0.0 };
        (baseline + positive - maximum * f64::from(self.negative_signal)).clamp(minimum, maximum)
    }

    fn output_db(self, base_db: f64, minimum_db: f64, maximum_db: f64) -> f64 {
        // Use the same linear-amplitude curve as Color Distortion's output
        // envelope. The dB parameter's native floor and ceiling still apply.
        let base = 10_f64.powf(base_db / 20.0);
        let maximum = 10_f64.powf(maximum_db / 20.0);
        let depth = f64::from(self.positive_depth);
        let baseline = base * (1.0 - depth.min(1.0));
        let peak = (base + depth * maximum).min(maximum);
        let mut gain = baseline - maximum * f64::from(self.negative_signal);
        if depth > 0.0 {
            gain += (peak - baseline) * f64::from(self.positive_signal) / depth;
        }
        (20.0 * gain.max(10_f64.powf(minimum_db / 20.0)).log10()).clamp(minimum_db, maximum_db)
    }
}

/// Transient patch modulation. The worker receives it on the same clock as
/// configuration and MIDI, separately from the host's recallable settings.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct EngineParameterModulation {
    pub engine: Engine,
    pub mask: u32,
    pub offsets: [f32; PARAMS],
    pub output_envelope: Option<EngineOutputEnvelope>,
}

impl EngineParameterModulation {
    fn apply(self, mut settings: Settings) -> Settings {
        if self.engine != settings.engine || self.mask == 0 {
            return settings;
        }

        let engine = settings.engine as usize;
        let mut values = plain_values(settings);
        let mut active = self.mask;
        while active != 0 {
            let index = active.trailing_zeros() as usize;
            active &= active - 1;
            let Some(spec) = graph::specs(engine).get(index) else {
                continue;
            };
            let offset = self.offsets[index];
            if offset != 0.0 && offset.is_finite() {
                let base = graph::normalize(engine, index, values[index]);
                values[index] = graph::denormalize(engine, index, base + f64::from(offset));
            }
            if let Some(envelope) = self
                .output_envelope
                .filter(|shape| shape.parameter == index)
            {
                values[index] = envelope.output_value(values[index], spec.lo, spec.hi);
            }
        }

        if settings.engine == Engine::Memory {
            let p = &mut settings.material;
            p.sustain = values[0] >= 0.5;
            p.rate = values[1];
            p.drive = values[2];
            p.yield_resistance = values[3];
            p.coupling = values[4];
            p.recovery = values[5];
            p.loss = values[6];
            p.level = values[7];
        } else {
            settings.patch.values = values;
        }
        settings
    }
}

#[derive(Clone, Copy)]
pub enum Command {
    Configure(Settings),
    ConfigureAt(Settings, u64),
    ModulateAt(EngineParameterModulation, u64),
    Action(Action),
    Timed(Engine, Action, u64),
    TimedBoard(Action, u64),
    BoardPedal(bool, u64),
    TimedReset(u64),
    RecreateAt(u64),
    Slot(usize, Action),
}
pub type AudioFrame = (u64, u64, [f32; 2]);

pub struct Bus {
    pub sample_rate: f64,
    pub(crate) learning_requests: ArrayQueue<std::sync::mpsc::SyncSender<hyacinth_dsp::engines::LearningSnapshot>>,
    pub commands: ArrayQueue<Command>,
    pub audio: ArrayQueue<AudioFrame>,
    pub input: ArrayQueue<(u64,[f32;2])>,
    pub view: Mutex<(Engine, View)>,
    parameter_view: [AtomicU64; PARAMS],
    parameter_mask: AtomicU64,
    pub mix: Mutex<View>,
    pub memory: Mutex<Option<hyacinth_dsp::Snapshot>>,
    pub stop: AtomicBool,
    pub realtime: AtomicBool,
    pub underruns: AtomicU64,
    pub render_until: AtomicU64,
    pub view_requested: AtomicBool,
}
impl Bus {
    pub fn new(prefill: usize) -> Self {
        Self {
            sample_rate: 48000.,
            learning_requests: ArrayQueue::new(1),
            commands: ArrayQueue::new(256),
            audio: ArrayQueue::new(prefill + 128),
            input: ArrayQueue::new((prefill+256).max(4096)),
            view: Mutex::new((Engine::Memory, View::default())),
            parameter_view: std::array::from_fn(|_| AtomicU64::new(0)),
            parameter_mask: AtomicU64::new(0),
            mix: Mutex::new(View::default()),
            memory: Mutex::new(None),
            stop: AtomicBool::new(false),
            realtime: AtomicBool::new(true),
            underruns: AtomicU64::new(0),
            render_until: AtomicU64::new(0),
            view_requested: AtomicBool::new(false),
        }
    }
    pub fn action(&self, a: Action) {
        let _ = self.commands.push(Command::Action(a));
    }

    fn publish_parameter_view(&self, settings: &EngineSettings, amp_readout: Option<(usize, f32)>) {
        let (engine_tag, mask, mut values) = match (settings.applied, settings.modulation) {
            (Some(applied), Some(modulation)) if applied.engine == modulation.engine => {
                ((applied.engine as u64 + 1) << 32, modulation.mask, plain_values(applied))
            }
            _ => (0, 0, [0.0; PARAMS]),
        };
        if let Some((parameter, value)) = amp_readout {
            values[parameter] = f64::from(value);
        }
        for (index, (slot, plain)) in self.parameter_view.iter().zip(values).enumerate() {
            // Tag each value with the engine so a newly selected engine cannot
            // display the previous engine's value at the same parameter index.
            let readout = if mask & (1 << index) != 0 {
                engine_tag | u64::from((plain as f32).to_bits())
            } else {
                0
            };
            slot.store(readout, Ordering::Relaxed);
        }
    }

    pub(crate) fn engine_modulation_value(&self, engine: Engine, index: usize) -> Option<f32> {
        let readout = self.parameter_view.get(index)?.load(Ordering::Relaxed);
        let requested = self.parameter_mask.load(Ordering::Acquire);
        let engine_tag = engine as u64 + 1;
        (readout >> 32 == engine_tag
            && requested >> 32 == engine_tag
            && requested & (1 << index) != 0
            && !self.stop.load(Ordering::Relaxed))
        .then(|| f32::from_bits(readout as u32))
    }

    pub(crate) fn mark_parameter_routes(&self, engine: Engine, mask: u32) {
        let tagged_mask = ((engine as u64 + 1) << 32) | u64::from(mask);
        self.parameter_mask.store(tagged_mask, Ordering::Release);
    }
}
#[derive(Copy, Clone)]
enum Destination {
    Legacy(Engine),
    AllSlots,
    PianoSlots,
}

enum ScheduledEvent {
    Configure(Settings),
    Modulate(EngineParameterModulation),
    Action(Destination, Action),
    Reset,
    Recreate,
}

#[derive(Default)]
struct EngineSettings {
    nominal: Option<Settings>,
    applied: Option<Settings>,
    modulation: Option<EngineParameterModulation>,
}

impl EngineSettings {
    fn configure(&mut self, nominal: Settings, rack: &mut Rack, board: &mut Option<BoardAudio>, epoch: &mut u64) {
        if self.nominal.is_none_or(|old| old.engine != nominal.engine) {
            self.modulation = None;
        }
        self.nominal = Some(nominal);
        self.update_field_tuning(rack, board.as_mut());
        let adjusted = self.modulation.map_or(nominal, |m| m.apply(nominal));
        configure(rack, board, &mut self.applied, epoch, adjusted);
    }

    fn modulate(&mut self, modulation: EngineParameterModulation, rack: &mut Rack, board: &mut Option<BoardAudio>, epoch: &mut u64) {
        if self.nominal.is_some_and(|nominal| nominal.engine == modulation.engine) {
            self.modulation = Some(modulation).filter(|m| m.mask != 0);
            self.update_field_tuning(rack, board.as_mut());
            self.apply(rack, board, epoch);
        }
    }

    fn update_field_tuning(&self, rack: &mut Rack, board: Option<&mut BoardAudio>) {
        let tuning = self.nominal
            .filter(|s| self.modulation.is_some() && matches!(s.engine, Engine::Tube | Engine::Excitable | Engine::Soliton))
            .map(|s| (s.engine, s.patch));
        rack.set_field_tuning_patch(tuning);
        if let Some(board) = board {
            board.renderer.set_front_field_tuning_patch(tuning);
        }
    }

    fn apply(&mut self, rack: &mut Rack, board: &mut Option<BoardAudio>, epoch: &mut u64) {
        if let Some(nominal) = self.nominal {
            let adjusted = self.modulation.map_or(nominal, |m| m.apply(nominal));
            if self.applied != Some(adjusted) {
                configure(rack, board, &mut self.applied, epoch, adjusted);
            }
        }
    }
}

pub(crate) struct BoardAudio {
    renderer: GraphRenderer,
    front: Engine,
    engaged: bool,
}
impl BoardAudio {
    fn enter(&mut self, rack: &mut Rack) {
        if !self.engaged && rack.engine == self.front {
            self.engaged = self.renderer.swap_front_rack(rack);
        }
    }
    fn leave(&mut self, rack: &mut Rack) {
        if self.engaged {
            self.renderer.all_notes_off();
            self.renderer.midi_pedal(false);
            self.renderer.swap_front_rack(rack);
            self.engaged = false;
        }
    }
    fn update_controls(&mut self, s: Settings, previous: Option<Settings>) {
        self.renderer.set_voice_limits(s.voices, s.front_voice_limit());
        self.renderer.set_running(true);
        self.renderer.set_midi_mode(!s.running);
        self.renderer.set_rate_lock(s.rate_lock,s.free_note.unwrap_or(60));
        if self.front != s.engine {
            return;
        }
        self.renderer.set_front_voice_amp(s.voice_amp);
        let values = plain_values(s);
        let old = previous
            .filter(|prev| prev.engine == s.engine)
            .map(plain_values);
        for index in 0..graph::specs(s.engine as usize).len() {
            if old.as_ref().is_none_or(|prev| prev[index] != values[index]) {
                self.renderer.set_face(
                    index,
                    graph::normalize(s.engine as usize, index, values[index]),
                );
            }
        }
    }
}
pub struct Worker {
    pub bus: Arc<Bus>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    #[cfg(test)]
    pub fn new(sr: f64) -> Self {
        Self::with_board(sr, BoardStore::default())
    }
    pub fn with_board(sr: f64, store: BoardStore) -> Self {
        Self::spawn(sr, store, false, false, 1024)
    }
    pub fn clocked(sr: f64, store: BoardStore, offline: bool, latency: usize) -> Self {
        Self::spawn(sr, store, true, offline, latency)
    }
    fn spawn(sr: f64, store: BoardStore, clocked: bool, offline: bool, prefill: usize) -> Self {
        let bus = Arc::new(Bus {sample_rate: sr, ..Bus::new(prefill)});
        bus.realtime.store(!offline, Ordering::Relaxed);
        let b = bus.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("Hyacinth engines".into())
            .spawn(move || {
                let mut rack = Rack::new(sr);
                let _ = ready_tx.send(());
                let mut epoch = 0;
                let mut block = [[0f32; 2]; 128];
                let mut ticks = 0;
                let mut pending: Vec<(u64, ScheduledEvent)> = Vec::with_capacity(256);
                let mut render_position = 0u64;
                let mut pending_input:Option<(u64,[f32;2])>=None;
                let mut active: Option<BoardAudio> = None;
                let mut revision = u64::MAX;
                let mut settings = EngineSettings::default();
                while !b.stop.load(Ordering::Relaxed) {
                    if let Some(reply) = b.learning_requests.pop() {
                        if rack.engine == Engine::Learning {
                            if let Some(snapshot) = rack.learning_snapshot() { let _ = reply.try_send(snapshot); }
                        }
                    }
                    let realtime = b.realtime.load(Ordering::Relaxed);
                    rack.set_omni_realtime(realtime);
                    let changed = store.revision();
                    if changed != revision {
                        revision = changed;
                        if let Some(g) = store.snapshot() {
                            if let Some(front) = g.slots.iter().find(|n| n.id == 0) {
                                let state = active.get_or_insert_with(|| BoardAudio {
                                    renderer: GraphRenderer::new(sr),
                                    front: Engine::from_index(front.engine),
                                    engaged: false,
                                });
                                let new_front = Engine::from_index(front.engine);
                                if state.front != new_front {
                                    state.leave(&mut rack);
                                }
                                state.front = new_front;
                                if state.renderer.configure(&g).is_ok() {
                                    if let Some(s) = settings.applied {
                                        settings.update_field_tuning(&mut rack, Some(state));
                                        state.enter(&mut rack);
                                        state.update_controls(s, None);
                                    }
                                } else {
                                    active = None;
                                }
                            }
                        } else {
                            if let Some(state) = active.as_mut() {
                                state.leave(&mut rack);
                            }
                            active = None;
                        }
                    }
                    if let Some(board) = active.as_mut() {
                        board.renderer.set_omni_realtime(realtime);
                        if let Some(s) = settings.applied {
                            board.renderer.set_voice_limits(s.voices, s.front_voice_limit());
                            board.renderer.set_midi_mode(!s.running);
                            board.renderer.set_rate_lock(s.rate_lock,s.free_note.unwrap_or(60));
                        }
                    }
                    // Input events are published before the rack advances its render clock.
                    let available = if clocked {
                        b.render_until
                            .load(Ordering::Acquire)
                            .saturating_sub(render_position)
                    } else {
                        block.len() as u64
                    };
                    let relative = |offset: u64| {
                        if clocked {
                            offset.saturating_sub(render_position)
                        } else {
                            offset
                        }
                    };
                    while let Some(c) = b.commands.pop() {
                        match c {
                            Command::Configure(s) => {
                                settings.configure(s, &mut rack, &mut active, &mut epoch);
                            }
                            Command::ConfigureAt(s, offset) => {
                                pending.push((relative(offset), ScheduledEvent::Configure(s)));
                            }
                            Command::ModulateAt(modulation, offset) => {
                                pending.push((relative(offset), ScheduledEvent::Modulate(modulation)));
                            }
                            Command::Slot(slot, a) => {
                                if let Some(board) = active.as_mut() {
                                    board.renderer.action(slot, a);
                                }
                            }
                            Command::Action(a) => {
                                if let Some(board) =
                                    active.as_mut().filter(|v| v.front == rack.engine)
                                {
                                    board.renderer.action(0, a);
                                } else {
                                    rack.action(a);
                                }
                            }
                            Command::Timed(engine, a, offset) => pending.push((
                                relative(offset),
                                ScheduledEvent::Action(Destination::Legacy(engine), a),
                            )),
                            Command::TimedBoard(a, offset) => pending.push((
                                relative(offset),
                                ScheduledEvent::Action(Destination::AllSlots, a),
                            )),
                            Command::RecreateAt(offset)=>{pending.push((relative(offset),ScheduledEvent::Recreate));}
                            Command::TimedReset(offset) => {
                                pending.push((relative(offset), ScheduledEvent::Reset));
                            }
                            Command::BoardPedal(on, offset) => pending.push((
                                relative(offset),
                                ScheduledEvent::Action(Destination::PianoSlots, Action::Hold(on)),
                            )),
                        }
                    }
                    if available > 0 && b.audio.len() < prefill {
                        let count = available.min(block.len() as u64) as usize;
                        let mut start = 0;
                        while start < count {
                            let mut i = 0;
                            while i < pending.len() {
                                if pending[i].0 > 0 {
                                    i += 1;
                                    continue;
                                }
                                let (_, event) = pending.remove(i);
                                let (dest, action) = match event {
                                    ScheduledEvent::Configure(s) => {
                                        settings.configure(s, &mut rack, &mut active, &mut epoch);
                                        continue;
                                    }
                                    ScheduledEvent::Modulate(modulation) => {
                                        settings.modulate(modulation, &mut rack, &mut active, &mut epoch);
                                        continue;
                                    }
                                    ScheduledEvent::Recreate => {
                                        rack=Rack::new(sr);rack.set_omni_realtime(realtime);
                                        active=None;revision=u64::MAX;settings=EngineSettings::default();
                                        continue;
                                    }
                                    ScheduledEvent::Reset => {
                                        reset_transport(&mut rack, &mut active);
                                        continue;
                                    }
                                    ScheduledEvent::Action(dest, action) => (dest, action),
                                };
                                match dest {
                                    Destination::Legacy(engine) => {
                                        if let Some(board) = active
                                            .as_mut()
                                            .filter(|g| g.engaged && g.front == engine)
                                        {
                                            board.renderer.action(0, action);
                                            continue;
                                        }
                                        let selected = rack.engine;
                                        rack.engine = engine;
                                        rack.action(action);
                                        rack.engine = selected;
                                    }
                                    Destination::AllSlots => {
                                        if let Some(board) = active.as_mut() {
                                            board.renderer.broadcast(action);
                                        }
                                    }
                                    Destination::PianoSlots => {
                                        if let Some(board) = active.as_mut() {
                                            if let Action::Hold(on) = action {
                                                board.renderer.midi_pedal(on);
                                            }
                                        }
                                    }
                                }
                            }
                            let len = pending
                                .iter()
                                .map(|a| a.0)
                                .min()
                                .unwrap_or(count as u64)
                                .min((count - start) as u64)
                                as usize;
                            let part = &mut block[start..start + len];
                            for (i,dst) in part.iter_mut().enumerate() {
                                let at=render_position+i as u64;
                                let input=loop {match pending_input.take().or_else(||b.input.pop()){Some((index,x)) if index==at=>break x,Some((index,_)) if index<at=>continue,Some(future)=>{pending_input=Some(future);break [0.;2]},None=>break [0.;2]}};
                                if let Some(board)=active.as_mut().filter(|v|v.front==rack.engine){
                                    board.renderer.set_audio_input(input);board.renderer.render(std::slice::from_mut(dst));
                                }else{rack.set_audio_input(input);rack.render(std::slice::from_mut(dst));}
                            }
                            for event in &mut pending {
                                event.0 = event.0.saturating_sub(len as u64);
                            }
                            for &sample in part.iter() {
                                let _ = b.audio.push((epoch, render_position, sample));
                                render_position += 1;
                            }
                            start += len;
                        }
                        ticks += 1;
                        if ticks % 12 == 0 && (!clocked || b.view_requested.load(Ordering::Relaxed))
                        {
                            let amp_readout = if let Some(board) =
                                active.as_ref().filter(|v| v.front == rack.engine)
                            {
                                board.renderer.front_voice_amp_readout()
                            } else {
                                rack.voice_amp_readout()
                            };
                            b.publish_parameter_view(&settings, amp_readout);
                            if let Ok(mut m) = b.memory.try_lock() {
                                *m = Some(rack.memory_snapshot());
                            }
                            if let Ok(mut v) = b.view.try_lock() {
                                *v = (
                                    rack.engine,
                                    if let Some(board) =
                                        active.as_mut().filter(|v| v.front == rack.engine)
                                    {
                                        if let Ok(mut mix) = b.mix.try_lock() {
                                            *mix = board.renderer.mix_view();
                                        }
                                        board.renderer.view(0).unwrap_or_default()
                                    } else {
                                        rack.view()
                                    },
                                );
                            }
                        }
                    } else {
                        std::thread::sleep(std::time::Duration::from_micros(500));
                    }
                }
            })
            .expect("engine worker");
        let _ = ready_rx.recv();
        while !clocked && bus.audio.len() < prefill {
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
        Self {
            bus,
            thread: Some(thread),
        }
    }
}
pub(crate) fn configure(
    rack: &mut Rack,
    active: &mut Option<BoardAudio>,
    settings: &mut Option<Settings>,
    epoch: &mut u64,
    s: Settings,
) {
    if let Some(board) = active.as_mut().filter(|board| board.front != s.engine) {
        board.leave(rack);
    }
    if let Some(old) = *settings {
        if old.running && (!s.running || old.engine != s.engine || old.free_note != s.free_note) {
            if let Some(note) = if old.engine == Engine::Percolation {
                Some(48)
            } else {
                old.free_note
            } {
                let selected = rack.engine;
                rack.engine = old.engine;
                rack.action(Action::Note(note, false, 0.));
                rack.engine = selected;
            }
        }
    }
    rack.set_voice_limit(s.front_voice_limit());
    rack.set_midi_mode(!s.running);
    rack.set_rate_lock(s.rate_lock,s.free_note.unwrap_or(60));
    rack.configure(s.engine, s.patch, true);
    rack.set_voice_amp(s.voice_amp);
    rack.material.configure(Params {
        running: true,
        ..s.material
    });
    rack.set_rhythm(s.rhythm);
    *epoch = s.epoch;
    if let Some(board) = active.as_mut() {
        board.enter(rack);
        board.update_controls(s, *settings);
    }
    if s.running
        && matches!(
            s.engine,
            Engine::Chain
                | Engine::Snow
                | Engine::Omni
                | Engine::Piano
                | Engine::Contact
                | Engine::Percolation
                | Engine::Ubiquitin
                | Engine::Quadrature
        )
    {
        if let Some(note) = if s.engine == Engine::Percolation {
            Some(48)
        } else {
            s.free_note
        } {
            if settings
                .map(|old| old.engine != s.engine || !old.running || old.free_note != s.free_note)
                .unwrap_or(true)
            {
                rack.action(Action::Note(note, true, 0.8));
            }
        }
    }
    *settings = Some(s);
}
fn reset_transport(rack: &mut Rack, active: &mut Option<BoardAudio>) {
    let selected = rack.engine;
    for index in 0..hyacinth_dsp::engines::ENGINE_COUNT {
        let engine = Engine::from_index(index);
        if active
            .as_ref()
            .is_some_and(|board| board.engaged && board.front == engine)
        {
            continue;
        }
        rack.engine = engine;
        rack.action(Action::TransportReset);
    }
    rack.engine = selected;
    if let Some(board) = active.as_mut() {
        board.renderer.broadcast(Action::TransportReset);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.bus.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod amplitude_tests {
    use super::*;

    #[test]
    fn timing_only_envelopes_preserve_native_voice_selection() {
        use hyacinth_dsp::engines::amp_envelope::EnvelopeConfig;
        let mut settings = Settings {
            rate_lock: false,
            engine: Engine::Piano, voices: 0, voice_amp: None,
            free_note: Some(60), patch: Patch::new(Engine::Piano), running: false,
            material: Params::default(), epoch: 0, rhythm: [0; 16],
        };
        settings.voice_amp = Some(VoiceAmpConfig {
            engine: Engine::Piano, parameter: None,
            envelopes: [EnvelopeConfig { attack: 0., decay: 0., sustain: 1., release: 0.4 }; 4],
            depths: [1., 0., 0., 0.],
        });
        assert_eq!(settings.front_voice_limit(), 0);
        settings.voices = 8;
        assert_eq!(settings.front_voice_limit(), 8);
    }

    #[test]
    fn free_linear_output_envelope_opens_zero_and_respects_negative_depth() {
        let envelope = EngineOutputEnvelope {
            parameter: 0, positive_depth: 1., positive_signal: 0.5, negative_signal: 0.,
        };
        assert_eq!(envelope.output_value(0., 0., 1.), 0.5);
        assert_eq!(envelope.output_value(0.2, 0., 1.), 0.5);
        let duck = EngineOutputEnvelope { negative_signal: 0.25, ..envelope };
        assert_eq!(duck.output_value(0., 0., 1.), 0.25);
        assert_eq!(EngineOutputEnvelope::default().output_value(0.4, 0., 1.), 0.4);
    }

    #[test]
    fn internally_polyphonic_midi_engines_apply_shared_output_envelope() {
        let engine = Engine::Percolation;
        let parameter = graph::specs(engine as usize).iter().position(|s| s.key == "volume").unwrap();
        let mut settings = Settings {
            rate_lock: false,
            engine, voices: 3, voice_amp: None, free_note: Some(60),
            patch: Patch::new(engine), running: false,
            material: Params::default(), epoch: 0, rhythm: [0; 16],
        };
        settings.patch.values[parameter] = 0.;
        let modulation = EngineParameterModulation {
            engine, mask: 1 << parameter, offsets: [0.; PARAMS],
            output_envelope: Some(EngineOutputEnvelope {
                parameter, positive_depth: 1., positive_signal: 0.5, negative_signal: 0.,
            }),
        };
        assert_eq!(modulation.apply(settings).patch.values[parameter], 0.5);
        assert_eq!(settings.patch.values[parameter], 0.);
    }
}
