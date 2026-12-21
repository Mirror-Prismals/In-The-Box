//! Compare deterministic auditions of an engine patch outside playback.
use crate::{board_store::plain_values, worker, Controls, DisplayState};
use egui_baseview::egui;
use hyacinth_dsp::{
    engines::{Action, Engine, LearningSnapshot, Patch, Rack},
    graph,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

const PERIOD: Duration = Duration::from_secs(6);
const BLOCK: usize = 128;
const BLOCKS: usize = 96; // Includes two Learning Oscillator wavetable rebuilds at 48 kHz.

struct Job {
    result: mpsc::Receiver<u32>,
    thread: Option<std::thread::JoinHandle<()>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
pub(crate) struct Activity {
    engine: Option<Engine>,
    next: Option<Instant>,
    job: Option<Job>,
    last: Option<(worker::Settings, f64)>,
    mask: u32,
}

impl Activity {
    pub fn refresh(
        &mut self,
        ui: &egui::Ui,
        controls: &Controls,
        display: &DisplayState,
        engine: Engine,
        patch: Patch,
        running: bool,
    ) {
        if self.engine != Some(engine) {
            *self = Self {
                engine: Some(engine),
                ..Default::default()
            };
        }
        if let Some(job) = &self.job {
            match job.result.try_recv() {
                Ok(mask) => {
                    self.mask = mask;
                    self.job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.mask = 0;
                    self.last = None;
                    self.job = None;
                }
            }
        }
        let now = Instant::now();
        if let Some(delay) = self.next.and_then(|t| t.checked_duration_since(now)) {
            ui.ctx().request_repaint_after(delay);
            return;
        }
        self.next = Some(now + PERIOD);
        let mut s = worker::Settings {
            engine,
            patch,
            running,
            voices: controls.voices.value() as usize,
            rate_lock: controls.rate_lock.value(),
            voice_amp: None,
            material: controls.dsp(),
            free_note: Some(controls.free_note.value() as u8),
            rhythm: *controls.rhythm.read().unwrap(),
            epoch: 0,
        };
        for i in 0..graph::specs(engine as usize).len() {
            if let Some(v) = display
                .engine_modulation_value(engine, i)
                .filter(|v| v.is_finite())
            {
                change(&mut s, i, v as f64);
            }
        }
        let bus = display.bus.try_read().ok().and_then(|b| b.clone());
        let rate = bus.as_ref().map_or(48000., |b| b.sample_rate);
        if self.last == Some((s, rate)) && !(engine == Engine::Learning && bus.is_some()) {
            ui.ctx().request_repaint_after(PERIOD);
            return;
        }
        let (tx, result) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        if let Ok(thread) = std::thread::Builder::new()
            .name("Hyacinth knob audition".into())
            .stack_size(8 << 20)
            .spawn(move || {
                let snapshot = bus.filter(|_| engine == Engine::Learning).and_then(|b| {
                    let (send, receive) = mpsc::sync_channel(1);
                    b.learning_requests.push(send).ok()?;
                    receive.recv_timeout(Duration::from_millis(25)).ok()
                });
                if let Some(mask) = measure(s, rate, snapshot.as_ref(), &stop) {
                    let _ = tx.send(mask);
                }
            })
        {
            self.last = Some((s, rate));
            self.job = Some(Job {
                result,
                cancel,
                thread: Some(thread),
            });
        }
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }

    pub fn draw(&self, ui: &egui::Ui, id: usize, center: egui::Pos2, radius: f32) {
        if radius <= 0. {
            return;
        }
        let alpha = ui.ctx().animate_bool_with_time(
            ui.id()
                .with(("knob-glow", self.engine.map(|e| e as usize), id)),
            self.mask & (1 << id) != 0,
            0.8,
        );
        if alpha == 0. {
            return;
        }
        for (width, opacity) in [(0.14, 22.), (0.075, 65.), (0.025, 195.)] {
            ui.painter().circle_stroke(
                center,
                radius,
                egui::Stroke::new(
                    (radius * width).max(0.75),
                    egui::Color32::from_rgba_unmultiplied(246, 218, 159, (alpha * opacity) as u8),
                ),
            );
        }
    }
}

fn change(s: &mut worker::Settings, i: usize, value: f64) {
    if s.engine != Engine::Memory {
        s.patch.values[i] = value;
        return;
    }
    let p = &mut s.material;
    match i {
        0 => p.sustain = value >= 0.5,
        1 => p.rate = value,
        2 => p.drive = value,
        3 => p.yield_resistance = value,
        4 => p.coupling = value,
        5 => p.recovery = value,
        6 => p.loss = value,
        7 => p.level = value,
        _ => {}
    }
}

// Every comparison starts at the same seed and receives identical excitation.
// Configure both branches through the same path, including the unchanged control.
fn audition(
    original: worker::Settings,
    moved: worker::Settings,
    rate: f64,
    snapshot: Option<&LearningSnapshot>,
    stop: &AtomicBool,
    mut accept: impl FnMut(usize, &[[f32; 2]]) -> bool,
) -> bool {
    let mut rack = Rack::new(rate);
    rack.set_omni_realtime(false);
    let mut previous = None;
    let mut epoch = 0;
    worker::configure(&mut rack, &mut None, &mut previous, &mut epoch, original);
    if let Some(snapshot) = snapshot {
        rack.restore_learning_snapshot(snapshot);
    }
    let mut block = [[0.; 2]; BLOCK];
    rack.render(&mut block);
    worker::configure(&mut rack, &mut None, &mut previous, &mut epoch, moved);
    let note = original.free_note.unwrap_or(60);
    if !original.running {
        rack.action(Action::Note(note, true, 0.8));
    } else if original.engine == Engine::Memory || original.engine == Engine::Kick {
        rack.action(Action::Trigger(1.));
    }
    let blocks = (BLOCKS as f64 * rate / 48000.).ceil() as usize;
    for n in 0..blocks {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        if !original.running && n == blocks * 3 / 4 {
            rack.action(Action::Note(note, false, 0.));
        }
        if original.engine == Engine::Quadrature {
            for (i, f) in block.iter_mut().enumerate() {
                let t = (n * BLOCK + i) as f32;
                rack.set_audio_input([(t * 0.041).sin() * 0.2, (t * 0.067).sin() * 0.2]);
                rack.render(std::slice::from_mut(f));
            }
        } else {
            rack.render(&mut block);
        }
        if !accept(n, &block) {
            return false;
        }
    }
    true
}

fn measure(
    s: worker::Settings,
    rate: f64,
    snapshot: Option<&LearningSnapshot>,
    stop: &AtomicBool,
) -> Option<u32> {
    let mut reference = Vec::with_capacity(BLOCK * BLOCKS);
    if !audition(s, s, rate, snapshot, stop, |_, frames| {
        reference.extend_from_slice(frames);
        true
    }) || !reference.iter().flatten().all(|x| x.is_finite())
    {
        return None;
    }
    let matches = |changed| {
        audition(s, changed, rate, snapshot, stop, |n, frames| {
            frames == &reference[n * BLOCK..(n + 1) * BLOCK]
        })
    };
    // Unchanged auditions must null before assigning differences to a knob.
    if !matches(s) {
        return None;
    }
    let values = plain_values(s);
    let mut mask = 0;
    for (i, spec) in graph::specs(s.engine as usize).iter().enumerate() {
        let candidates = if values[i] < (spec.lo + spec.hi) * 0.5 {
            [spec.hi, spec.lo]
        } else {
            [spec.lo, spec.hi]
        };
        let interior = if spec.choices.is_empty() {
            vec![graph::denormalize(s.engine as usize, i, 0.5)]
        } else {
            (1..spec.choices.len().saturating_sub(1))
                .map(|k| spec.lo + k as f64)
                .collect()
        };
        for v in candidates.into_iter().chain(interior) {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            if v == values[i] {
                continue;
            }
            let mut moved = s;
            change(&mut moved, i, v);
            if !matches(moved) {
                mask |= 1 << i;
                break;
            }
        }
    }
    Some(mask)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_engine_auditions_repeat_at_the_same_seed() {
        for index in 0..hyacinth_dsp::engines::ENGINE_COUNT {
            let engine = Engine::from_index(index);
            let settings = worker::Settings {
                engine,
                patch: Patch::new(engine),
                running: true,
                rate_lock: false,
                voices: 0,
                free_note: Some(60),
                material: Default::default(),
                voice_amp: None,
                epoch: 0,
                rhythm: [1; 16],
            };
            let mask = measure(settings, 48000., None, &AtomicBool::new(false))
                .unwrap_or_else(|| panic!("Unrepeatable audition for {}", engine.name()));
            eprintln!(
                "{}: {} responsive controls",
                engine.name(),
                mask.count_ones()
            );
        }
    }

    #[test]
    fn curiosity_unlocks_tension_and_freeze_disables_it() {
        let mut s = worker::Settings {
            engine: Engine::Learning,
            patch: Patch::new(Engine::Learning),
            running: true,
            rate_lock: false,
            voices: 0,
            free_note: Some(60),
            material: Default::default(),
            voice_amp: None,
            epoch: 0,
            rhythm: [0; 16],
        };
        let stop = AtomicBool::new(false);
        let mask = measure(s, 48000., None, &stop).unwrap();
        assert_ne!(mask & (1 << 3), 0, "Curiosity should glow on pure sine");
        assert_eq!(mask & (1 << 1), 0, "Tension cannot alter the pure sine");
        s.patch.values[3] = 0.7;
        assert_ne!(measure(s, 48000., None, &stop).unwrap() & (1 << 1), 0);
        s.patch.values[15] = 1.;
        assert_eq!(measure(s, 48000., None, &stop).unwrap() & (1 << 1), 0);
    }
}
