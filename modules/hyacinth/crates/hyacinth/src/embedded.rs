use crate::{ui, worker, AuditionEvent, Controls, DisplayState, Hyacinth};
use egui_baseview::egui;
use hyacinth_dsp::engines::{amp_envelope::VoiceAmpConfig, Engine, PARAMS};
use nih_plug::prelude::*;
use std::sync::{atomic::Ordering, Arc};
use std::time::{Duration, Instant};

/// Baseline delay between the host input clock and the rack output.
pub const LATENCY_SAMPLES: u32 = 1024;

pub struct EmbeddedHyacinth {
    hyacinth: Hyacinth,
    position: u64,
    silent_until: u64,
    latency: u32,
    offline: bool,
    worker_stalled: bool,
    pending_fresh: bool,
    last_parameter_modulation: Option<worker::EngineParameterModulation>,
    next_parameter_rebuild: u64,
    sample_rate: f32,
    level: f32,
    attack: f32,
    release: f32,
}

impl EmbeddedHyacinth {
    pub const LATENCY_SAMPLES: u32 = LATENCY_SAMPLES;

    pub fn new(
        controls: Arc<Controls>,
        display: Arc<DisplayState>,
        sample_rate: f32,
        offline: bool,
        max_buffer_size: u32,
    ) -> Option<Self> {
        if !sample_rate.is_finite() || !(1000.0..=1536000.0).contains(&sample_rate) {
            return None;
        }
        let latency = Self::latency_for(offline, max_buffer_size);
        // Bound the memory allocated per instance if a host supplies an invalid size.
        if latency > 262_144 {
            return None;
        }
        let worker = worker::Worker::clocked(
            sample_rate as f64,
            controls.board.clone(),
            offline,
            latency as usize,
        );
        let mut dsp = hyacinth_dsp::Renderer::new(sample_rate as f64);
        dsp.configure(controls.dsp());
        display.publish(dsp.snapshot());
        *display.bus.write().ok()? = Some(worker.bus.clone());
        let coefficient = |seconds: f32| (-1.0 / (sample_rate * seconds)).exp();
        Some(Self {
            hyacinth: Hyacinth {
                controls,
                display,
                dsp,
                worker: Some(worker),
                settings: None,
                epoch: 0,
                offline,
                note_owners: [0; 128],
                piano_note_counts: [0; 128],
                board_notes: [0; 128],
            },
            position: 0,
            silent_until: u64::from(latency),
            latency,
            offline,
            worker_stalled: false,
            pending_fresh: false,
            last_parameter_modulation: None,
            next_parameter_rebuild: 0,
            sample_rate,
            level: 0.0,
            attack: coefficient(0.005),
            release: coefficient(0.060),
        })
    }

    pub fn latency_for(offline: bool, max_buffer_size: u32) -> u32 {
        if offline {
            LATENCY_SAMPLES
        } else {
            // Give the worker one complete host callback and a little scheduling margin.
            LATENCY_SAMPLES.max(max_buffer_size.saturating_add(256))
        }
    }

    pub fn latency_samples(&self) -> u32 {
        self.latency
    }

    pub fn begin_block(&mut self) {
        self.begin_block_with_audition(None, |_| {});
    }

    pub(crate) fn begin_block_with_audition(
        &mut self,
        voice_amp: Option<VoiceAmpConfig>,
        audition: impl FnMut(AuditionEvent),
    ) {
        self.hyacinth
            .worker
            .as_ref()
            .expect("Hyacinth worker")
            .bus
            .view_requested
            .store(
                self.hyacinth.display.open.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
        if self.pending_fresh {
            if let Some(worker)=&self.hyacinth.worker {if worker.bus.commands.push(worker::Command::RecreateAt(self.position)).is_ok(){self.pending_fresh=false;}}
        }
        self.hyacinth.begin_processing(Some(self.position), voice_amp, audition);
    }

    /// The enclosing rack calls this immediately before the associated frame.
    pub fn event(&mut self, event: NoteEvent<()>) {
        self.hyacinth.handle_event(event, Some(self.position));
    }

    pub(crate) fn set_parameter_modulation(
        &mut self,
        offsets: [f32; PARAMS],
        mask: u32,
        output_envelope: Option<worker::EngineOutputEnvelope>,
    ) -> bool {
        if mask == 0 && self.last_parameter_modulation.is_none() {
            return true;
        }
        let Some(settings) = self.hyacinth.settings else {
            return false;
        };
        let mut modulation = worker::EngineParameterModulation {
            engine: settings.engine,
            offsets,
            mask,
            output_envelope,
        };
        let (rebuild_mask, seconds) = match settings.engine {
            // These controls render new hits, state lattices, or wavetables.
            // Other controls, including their mixer gains, keep the fast clock.
            Engine::Kick => ((1 << 19) - 1, 0.050),
            Engine::Chain => (0b11, 0.045),
            Engine::Snow => (0b111, 0.045),
            Engine::Omni => (0b1_1111, 0.035),
            Engine::Percolation => (0b110, 0.045),
            _ => (0, 0.0),
        };
        let last = self
            .last_parameter_modulation
            .filter(|previous| previous.engine == settings.engine);
        if let Some(last) = last.filter(|_| self.position < self.next_parameter_rebuild) {
            let mut kept = last.mask & mask & rebuild_mask;
            while kept != 0 {
                let index = kept.trailing_zeros() as usize;
                kept &= kept - 1;
                modulation.offsets[index] = last.offsets[index];
            }
        }
        if self.last_parameter_modulation == Some(modulation) {
            return true;
        }
        let mut rebuilding = rebuild_mask & mask;
        let mut rebuild_changed = false;
        while rebuilding != 0 {
            let index = rebuilding.trailing_zeros() as usize;
            rebuilding &= rebuilding - 1;
            rebuild_changed |= last.is_none_or(|p| p.offsets[index] != modulation.offsets[index]);
        }
        let bus = &self.hyacinth.worker.as_ref().expect("Hyacinth worker").bus;
        if bus
            .commands
            .push(worker::Command::ModulateAt(modulation, self.position))
            .is_ok()
        {
            if last.is_none_or(|last| last.mask != mask) {
                bus.mark_parameter_routes(settings.engine, mask);
            }
            self.last_parameter_modulation = Some(modulation).filter(|m| m.mask != 0);
            if rebuild_changed {
                self.next_parameter_rebuild =
                    self.position + (self.sample_rate * seconds).ceil() as u64;
            }
            true
        } else {
            false
        }
    }

    pub(crate) fn queue_fresh(&mut self) {
        self.hyacinth.epoch=self.hyacinth.epoch.wrapping_add(1);self.pending_fresh=true;
    }
    pub fn reset(&mut self) {
        // Preserve the monotonic clock: a rendering worker can still hold samples
        // for the preceding transport state, and the new delay line starts empty.
        self.silent_until = self.position + u64::from(self.latency);
        self.worker_stalled = false;
        self.level = 0.0;
        self.next_parameter_rebuild = 0;
        self.set_parameter_modulation([0.0; PARAMS], 0, None);
        self.event(NoteEvent::MidiCC {
            timing: 0,
            channel: 0,
            cc: 120,
            value: 0.0,
        });
    }

    pub fn level_tap(&self) -> f32 {
        self.level
    }

    pub fn underrun_count(&self) -> u64 {
        self.hyacinth
            .worker
            .as_ref()
            .expect("Hyacinth worker")
            .bus
            .underruns
            .load(Ordering::Relaxed)
    }

    pub fn frame(&mut self) -> [f32;2]{self.frame_with_input([0.;2])}
    pub fn frame_with_input(&mut self,input:[f32;2]) -> [f32; 2] {
        let render_at = self.position;
        self.position += 1;
        let bus = &self.hyacinth.worker.as_ref().expect("Hyacinth worker").bus;
        if bus.input.push((render_at,input)).is_err(){bus.underruns.fetch_add(1,Ordering::Relaxed);}
        bus.render_until.store(self.position, Ordering::Release);
        let sample = match render_at.checked_sub(u64::from(self.latency)) {
            Some(expected) => {
                let frame = Self::take_sample(bus, expected, self.offline && !self.worker_stalled);
                if render_at < self.silent_until {
                    [0.0; 2]
                } else if let Some(frame) = frame {
                    frame
                } else {
                    bus.underruns.fetch_add(1, Ordering::Relaxed);
                    self.worker_stalled = self.offline;
                    [0.0; 2]
                }
            }
            None => [0.0; 2],
        };
        let level = sample[0].abs().max(sample[1].abs()).min(1.0);
        let coefficient = if level > self.level {
            self.attack
        } else {
            self.release
        };
        self.level = level + coefficient * (self.level - level);
        if self.level.abs() < 1e-20 {
            self.level = 0.0;
        }
        sample
    }

    fn take_sample(bus: &worker::Bus, expected: u64, offline: bool) -> Option<[f32; 2]> {
        let deadline = offline.then(|| Instant::now() + Duration::from_secs(1));
        loop {
            match bus.audio.pop() {
                Some((_, index, sample)) => {
                    if index == expected {
                        return Some(sample.map(|x| if x.is_finite() { x } else { 0.0 }));
                    }
                    // The worker emits every index in increasing order. A late frame
                    // is discarded instead of shifting the musical timeline.
                    debug_assert!(index < expected);
                }
                None => {
                    if deadline.is_some_and(|deadline| Instant::now() < deadline) {
                        std::thread::yield_now();
                    } else {
                        return None;
                    }
                }
            }
        }
    }
}

pub struct EmbeddedHyacinthPanel {
    controls: Arc<Controls>,
    display: Arc<DisplayState>,
    state: ui::UiState,
}

impl EmbeddedHyacinthPanel {
    pub fn new(controls: Arc<Controls>, display: Arc<DisplayState>) -> Self {
        Self {
            controls,
            display,
            state: ui::UiState::default(),
        }
    }

    pub fn preferred_size(&self) -> [f32; 2] {
        [1100.0, 760.0]
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.display.open.store(visible, Ordering::Release);
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, host: Option<&Arc<dyn GuiContext>>) {
        let setter = host.map(|host| ParamSetter::new(host.as_ref()));
        ui::draw_inside(
            ui,
            &mut self.state,
            &self.controls,
            &self.display,
            setter.as_ref(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyacinth_dsp::engines::{Action, Engine};

    fn synth(offline: bool) -> EmbeddedHyacinth {
        EmbeddedHyacinth::new(
            Arc::new(Controls::default()),
            Arc::new(DisplayState::default()),
            48_000.0,
            offline,
            512,
        )
        .unwrap()
    }

    fn pressed() -> NoteEvent<()> {
        NoteEvent::NoteOn {
            timing: 0,
            voice_id: None,
            channel: 0,
            note: 60,
            velocity: 0.9,
        }
    }

    #[test]
    fn editor_audition_tracks_accepted_notes_for_the_playing_engine() {
        let mut module = synth(true);
        let display = module.hyacinth.display.clone();
        let mut received = Vec::new();
        let send = |engine, action| display.engine_actions.push((engine, action)).ok().unwrap();
        send(Engine::Memory, Action::Note(60, true, 0.9));
        send(Engine::Kick, Action::Note(48, true, 0.9));
        send(Engine::Memory, Action::Note(60, false, 0.0));
        send(Engine::Memory, Action::Reset);
        module.begin_block_with_audition(None, |event| received.push(event));
        assert_eq!(
            received,
            [
                AuditionEvent::Note { note: 60, on: true },
                AuditionEvent::Note { note: 60, on: false },
                AuditionEvent::Clear,
            ]
        );

        received.clear();
        let engine = &module.hyacinth.controls.engine;
        let new_engine = Engine::Kick;
        unsafe {
            engine
                .as_ptr()
                .set_normalized_value(engine.preview_normalized(new_engine as i32));
        }
        send(new_engine, Action::Note(48, true, 0.9));
        module.begin_block_with_audition(None, |event| received.push(event));
        assert_eq!(
            received,
            [AuditionEvent::Clear, AuditionEvent::Note { note: 48, on: true }]
        );
    }

    #[test]
    fn midi_audio_arrives_at_the_rack_clock_and_drives_the_follower() {
        let mut early = synth(true);
        let mut late = synth(true);
        let mut quiet = synth(true);
        for module in [&mut early, &mut late, &mut quiet] {
            module.begin_block();
        }
        early.event(pressed());
        let latency = LATENCY_SAMPLES as usize;
        let shift = 79;
        let mut first_early = None;
        let mut first_late = None;
        let mut peak = 0.0f32;
        for index in 0..(latency + shift + 240) {
            if index == shift {
                late.event(pressed());
            }
            let a = early.frame();
            let b = late.frame();
            let reference = quiet.frame();
            if index < latency {
                assert_eq!((a, b, reference), ([0.0; 2], [0.0; 2], [0.0; 2]));
            }
            if a != reference && first_early.is_none() {
                first_early = Some(index);
            }
            if b != reference && first_late.is_none() {
                first_late = Some(index);
            }
            peak = peak.max(early.level_tap());
        }
        for module in [&early, &late, &quiet] {
            assert_eq!(module.underrun_count(), 0);
        }
        let first_early = first_early.expect("original Hyacinth engine produced a note");
        assert_eq!(first_late, Some(first_early + shift));
        assert!(
            peak > 1e-6,
            "the delivered instrument audio drives the follower"
        );
    }

    #[test]
    fn live_latency_covers_large_host_blocks() {
        assert_eq!(EmbeddedHyacinth::latency_for(false, 512), 1024);
        assert_eq!(EmbeddedHyacinth::latency_for(false, 2048), 2304);
        assert_eq!(EmbeddedHyacinth::latency_for(true, 2048), 1024);
    }

    #[test]
    fn late_worker_output_is_never_replayed() {
        let bus = worker::Bus::new(1024);
        assert!(EmbeddedHyacinth::take_sample(&bus, 0, false).is_none());
        bus.audio.push((0, 0, [0.9; 2])).unwrap();
        bus.audio.push((0, 1, [0.2; 2])).unwrap();
        assert_eq!(
            EmbeddedHyacinth::take_sample(&bus, 1, false),
            Some([0.2; 2])
        );
    }
}
