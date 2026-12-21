use super::*;
use crossbeam_queue::ArrayQueue;
use std::sync::atomic::AtomicBool;
use std::thread::{self, JoinHandle};
/// Analysis window; fourfold overlap is retained at each resolution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Window {
    Small,
    Medium,
    #[default]
    Original,
}
impl Window {
    pub fn from_index(index: i32) -> Self {
        match index {
            0 => Self::Small,
            1 => Self::Medium,
            _ => Self::Original,
        }
    }
    pub fn samples(self) -> usize {
        match self {
            Self::Small => 512,
            Self::Medium => 1024,
            Self::Original => 2048,
        }
    }
    pub(crate) fn worker_headroom(self, kind: Kind) -> usize {
        if kind == Kind::Surprise {
            // Short hops wake the recurrence worker more often. Keep an extra
            // 256 frames of scheduling margin for the smallest window.
            if self == Self::Small {
                768
            } else {
                WORKER_HEADROOM
            }
        } else {
            self.hop()
        }
    }
    pub fn hop(self) -> usize {
        self.samples() / 4
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Settings {
    pub window: Window,
    pub params: Params,
    pub reset: u64,
    pub thermal: Option<thermal_dsp::Params>,
    pub gravity: Option<gravity_dsp::Params>,
    pub temporal: Option<temporal_dsp::Params>,
}
impl Settings {
    pub fn thermal(params: thermal_dsp::Params, reset: u64) -> Self {
        Self {
            window: Window::default(),
            params: Params::default(),
            reset,
            thermal: Some(params),
            gravity: None,
            temporal: None,
        }
    }
    pub fn gravity(params: gravity_dsp::Params) -> Self {
        Self {
            gravity: Some(params),
            ..Self::default()
        }
    }
    pub fn temporal(params: temporal_dsp::Params) -> Self {
        Self {
            temporal: Some(params),
            ..Self::default()
        }
    }
    pub fn kind(&self) -> Kind {
        if self.temporal.is_some() {
            Kind::Temporal
        } else if self.gravity.is_some() {
            Kind::Gravity
        } else if self.thermal.is_some() {
            Kind::Thermal
        } else {
            Kind::Surprise
        }
    }
    pub fn bypass(&mut self) {
        self.params.0[7] = 0.;
        if let Some(p) = &mut self.temporal {
            p.0[7] = 0.;
        }
        if let Some(p) = &mut self.gravity {
            p.0[6] = 0.;
        }
        if let Some(p) = &mut self.thermal {
            p.0[7] = 0.;
        }
    }
}
/// Processing law, independent of either product's legacy filter type IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Surprise = 0,
    Thermal = 1,
    Gravity = 2,
    Temporal = 3,
}
impl Kind {
    pub fn from_flags(
        surprise: bool,
        thermal: bool,
        gravity: bool,
        temporal: bool,
    ) -> Option<Self> {
        if temporal {
            Some(Self::Temporal)
        } else if gravity {
            Some(Self::Gravity)
        } else if thermal {
            Some(Self::Thermal)
        } else if surprise {
            Some(Self::Surprise)
        } else {
            None
        }
    }
    fn bit(self) -> u8 {
        1 << (self as u8)
    }
}
/// Inline thresholds reserve room for two physical filters and surrounding DSP.
/// Scale by sample rate so a 64/128-frame budget at 48 kHz keeps its duration.
fn inline_mask(fs: f64, maximum_block: usize) -> u8 {
    if maximum_block > STREAM_DELAY {
        return 15;
    }
    let budget = maximum_block as f64 / fs;
    let mut mask = 0;
    if budget >= 64. / 48000. {
        mask |= Kind::Gravity.bit();
    }
    if budget >= 128. / 48000. {
        mask |= Kind::Thermal.bit() | Kind::Temporal.bit();
    }
    mask
}
fn inline_mask_for(fs: f64, maximum_block: usize, window: Window) -> u8 {
    let mut mask = inline_mask(fs, maximum_block);
    for kind in [Kind::Surprise, Kind::Thermal, Kind::Gravity, Kind::Temporal] {
        let interval = window.hop() + window.worker_headroom(kind);
        // A worker cannot be guaranteed to finish inside the current host callback.
        if maximum_block > interval {
            mask |= kind.bit();
        }
    }
    mask
}
pub fn kind_latency(kind: Kind, fs: f64, maximum_block: usize) -> usize {
    kind_latency_window(kind, Window::Original, fs, maximum_block)
}
pub fn kind_latency_window(kind: Kind, window: Window, fs: f64, maximum_block: usize) -> usize {
    let inline = inline_mask_for(fs, maximum_block, window) & kind.bit() != 0;
    window.samples()
        + if inline {
            0
        } else {
            window.worker_headroom(kind)
        }
}
pub fn kinds_latency(kinds: [Option<Kind>; 2], order: u8, fs: f64, maximum_block: usize) -> usize {
    let d = kinds.map(|k| k.map_or(0, |k| kind_latency(k, fs, maximum_block)));
    if order == 0 {
        d[0].max(d[1])
    } else {
        d[0] + d[1]
    }
}
struct Engine {
    prediction: Option<Core>,
    thermal: Option<thermal_dsp::Core>,
    gravity: Option<gravity_dsp::Core>,
    temporal: Option<temporal_dsp::Core>,
    active: Kind,
    pub meter: Meter,
}
impl Engine {
    fn new(fs: f64, mask: u8) -> Self {
        Self {
            prediction: (mask & Kind::Surprise.bit() != 0)
                .then(|| Core::new(fs, Params::default())),
            thermal: (mask & Kind::Thermal.bit() != 0)
                .then(|| thermal_dsp::Core::new(fs, Default::default())),
            gravity: (mask & Kind::Gravity.bit() != 0)
                .then(|| gravity_dsp::Core::new(fs, Default::default())),
            temporal: (mask & Kind::Temporal.bit() != 0)
                .then(|| temporal_dsp::Core::new(fs, Default::default())),
            active: Kind::Surprise,
            meter: Meter::default(),
        }
    }
    fn restart(&mut self, s: Settings) {
        self.active = s.kind();
        let size = s.window.samples();
        match self.active {
            Kind::Surprise => self.prediction.as_mut().unwrap().set_window(size),
            Kind::Thermal => self.thermal.as_mut().unwrap().set_window(size),
            Kind::Gravity => self.gravity.as_mut().unwrap().set_window(size),
            Kind::Temporal => self.temporal.as_mut().unwrap().set_window(size),
        }
        match self.active {
            Kind::Surprise => self
                .prediction
                .as_mut()
                .expect("prepared Surprise")
                .restart(s.params),
            Kind::Thermal => self
                .thermal
                .as_mut()
                .expect("prepared Thermal")
                .restart(s.thermal.unwrap()),
            Kind::Gravity => self
                .gravity
                .as_mut()
                .expect("prepared Gravity")
                .restart(s.gravity.unwrap()),
            Kind::Temporal => self
                .temporal
                .as_mut()
                .expect("prepared Temporal")
                .restart(s.temporal.unwrap()),
        }
        self.meter = Meter::default();
    }
    fn reset_model(&mut self) {
        match self.active {
            Kind::Surprise => self.prediction.as_mut().unwrap().reset_model(),
            Kind::Thermal => self.thermal.as_mut().unwrap().reset_motion(),
            Kind::Gravity => self.gravity.as_mut().unwrap().reset(),
            Kind::Temporal => self.temporal.as_mut().unwrap().reset(),
        }
    }
    fn process_hop(&mut self, x: &Hop, s: Settings, y: &mut Hop) {
        if self.active != s.kind() {
            self.restart(s);
        }
        let h = s.window.hop();
        match self.active {
            Kind::Surprise => {
                let c = self.prediction.as_mut().unwrap();
                c.process_hop(&x[..h], s.params, &mut y[..h]);
                self.meter = c.meter;
            }
            Kind::Thermal => {
                let c = self.thermal.as_mut().unwrap();
                c.process_hop(&x[..h], s.thermal.unwrap(), &mut y[..h]);
                let m = c.meter;
                self.meter = Meter {
                    input: m.input,
                    surprise: m.output,
                    confidence: m.motion,
                    weights: m.weights,
                    ..Meter::default()
                };
            }
            Kind::Gravity => {
                let c = self.gravity.as_mut().unwrap();
                c.process_hop(&x[..h], s.gravity.unwrap(), &mut y[..h]);
                let m = c.meter;
                self.meter = Meter {
                    input: m.input,
                    surprise: m.output,
                    confidence: m.bend,
                    lag: m.center,
                    ..Meter::default()
                };
            }
            Kind::Temporal => {
                let c = self.temporal.as_mut().unwrap();
                c.process_hop(&x[..h], s.temporal.unwrap(), &mut y[..h]);
                let m = c.meter;
                self.meter = Meter {
                    input: m.delays,
                    surprise: m.energy,
                    confidence: m.spread,
                    lag: m.maximum,
                    ..Meter::default()
                };
            }
        }
    }
}
struct Input {
    audio: Hop,
    settings: Settings,
    index: u64,
    epoch: u64,
}
struct Output {
    audio: Hop,
    index: u64,
    epoch: u64,
}
struct Mail {
    input: ArrayQueue<Input>,
    output: ArrayQueue<Output>,
    stop: AtomicBool,
    meter: Arc<MeterBus>,
}
fn configure_worker_priority() {
    #[cfg(target_os = "macos")]
    unsafe {
        extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        let _ = pthread_set_qos_class_self_np(0x21, 0);
    }
}
struct Worker {
    mail: Arc<Mail>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    fn new(fs: f64, meter: Arc<MeterBus>, mask: u8) -> Self {
        let mail = Arc::new(Mail {
            input: ArrayQueue::new(8),
            output: ArrayQueue::new(8),
            stop: AtomicBool::new(false),
            meter,
        });
        let shared = mail.clone();
        let mut core = Engine::new(fs, mask);
        let thread = thread::Builder::new()
            .name("SpectralFilter".into())
            .spawn(move || {
                configure_worker_priority();
                let mut epoch = u64::MAX;
                let mut reset = 0;
                while !shared.stop.load(Ordering::Acquire) {
                    while let Some(hop) = shared.input.pop() {
                        if hop.epoch != epoch {
                            core.restart(hop.settings);
                            epoch = hop.epoch;
                            reset = hop.settings.reset;
                        } else if hop.settings.reset != reset {
                            core.reset_model();
                            reset = hop.settings.reset;
                        }
                        let mut output = Output {
                            audio: [[0.; 2]; HOP],
                            index: hop.index,
                            epoch,
                        };
                        core.process_hop(&hop.audio, hop.settings, &mut output.audio);
                        shared.meter.publish(core.meter);
                        if shared.output.push(output).is_err() {
                            shared.meter.underruns.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    thread::park();
                }
            })
            .expect("Surprise prediction worker");
        Self {
            mail,
            thread: Some(thread),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.mail.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}
const QUEUED_HOPS: usize = 7;
pub struct Processor {
    direct: Box<Engine>,
    worker: Option<Worker>,
    direct_reset: u64,
    direct_epoch: u64,
    planned_inline: [u8; 3],
    offline: bool,
    kind: Kind,
    window: Window,
    meter: Arc<MeterBus>,
    input: Hop,
    output: Hop,
    queued: Box<[Hop]>,
    at: usize,
    frames: u64,
    input_index: u64,
    epoch: u64,
    pending: Option<Output>,
}
impl Processor {
    pub fn new(fs: f64, offline: bool, meter: Arc<MeterBus>) -> Self {
        Self::with_maximum_block(fs, offline, HOP, meter)
    }
    pub fn with_maximum_block(
        fs: f64,
        offline: bool,
        maximum_block: usize,
        meter: Arc<MeterBus>,
    ) -> Self {
        let planned_inline = [Window::Small, Window::Medium, Window::Original]
            .map(|w| inline_mask_for(fs, maximum_block, w));
        meter.configure_schedule(
            fs as f32,
            [Kind::Surprise, Kind::Thermal, Kind::Gravity, Kind::Temporal]
                .map(|kind| kind_latency(kind, fs, maximum_block)),
        );
        meter.configure_host_schedule(fs as f32, maximum_block);
        let direct_mask = if offline {
            15
        } else {
            planned_inline.into_iter().fold(0, |a, b| a | b)
        };
        let worker_mask = if offline {
            0
        } else {
            planned_inline.into_iter().fold(0, |a, b| a | (15 ^ b))
        };
        Self {
            direct: Box::new(Engine::new(fs, direct_mask)),
            worker: (worker_mask != 0).then(|| Worker::new(fs, meter.clone(), worker_mask)),
            direct_reset: 0,
            direct_epoch: u64::MAX,
            planned_inline,
            offline,
            kind: Kind::Surprise,
            window: Window::default(),
            meter,
            input: [[0.; 2]; HOP],
            output: [[0.; 2]; HOP],
            queued: vec![[[0.; 2]; HOP]; QUEUED_HOPS].into_boxed_slice(),
            at: 0,
            frames: 0,
            input_index: 0,
            epoch: 0,
            pending: None,
        }
    }
    pub fn is_inline(&self, kind: Kind) -> bool {
        self.is_inline_for(kind, Window::Original)
    }
    pub fn is_inline_for(&self, kind: Kind, window: Window) -> bool {
        self.planned_inline[window as usize] & kind.bit() != 0
    }
    pub fn latency_samples(&self, kind: Kind) -> usize {
        self.latency_for(kind, Window::Original)
    }
    pub fn latency_for(&self, kind: Kind, window: Window) -> usize {
        window.samples() - window.hop() + self.stream_delay_for(kind, window)
    }
    fn stream_delay_for(&self, kind: Kind, window: Window) -> usize {
        window.hop()
            + if self.is_inline_for(kind, window) {
                0
            } else {
                window.worker_headroom(kind)
            }
    }
    fn uses_worker(&self, kind: Kind, window: Window) -> bool {
        !self.offline && !self.is_inline_for(kind, window)
    }
    pub fn clear(&mut self) {
        self.at = 0;
        self.frames = 0;
        self.input_index = 0;
        self.epoch = self.epoch.wrapping_add(1);
        self.input.fill([0.; 2]);
        self.output.fill([0.; 2]);
        self.queued.fill([[0.; 2]; HOP]);
        self.pending = None;
        if let Some(w) = &self.worker {
            while w.mail.input.pop().is_some() {}
            while w.mail.output.pop().is_some() {}
        }
        self.meter.publish(Meter::default());
    }
    pub fn frame(&mut self, input: Stereo, settings: Settings) -> Stereo {
        let kind = settings.kind();
        if kind != self.kind || settings.window != self.window {
            self.clear();
            self.kind = kind;
            self.window = settings.window;
        }
        let h = settings.window.hop();
        let delay = self.stream_delay_for(kind, settings.window) as u64;
        let use_worker = self.uses_worker(kind, settings.window);
        if self.frames >= delay && (self.frames - delay) % h as u64 == 0 {
            let index = (self.frames - delay) / h as u64;
            self.output.fill([0.; 2]);
            if use_worker {
                let w = self.worker.as_ref().unwrap();
                loop {
                    let value = self.pending.take().or_else(|| w.mail.output.pop());
                    let Some(value) = value else {
                        self.meter.underruns.fetch_add(1, Ordering::Relaxed);
                        break;
                    };
                    if value.epoch != self.epoch || value.index < index {
                        continue;
                    }
                    if value.index == index {
                        self.output = value.audio;
                    } else {
                        self.pending = Some(value);
                        self.meter.underruns.fetch_add(1, Ordering::Relaxed);
                    }
                    break;
                }
            } else {
                self.output = self.queued[index as usize % QUEUED_HOPS];
            }
        }
        let result = if self.frames < delay {
            [0.; 2]
        } else {
            self.output[((self.frames - delay) % h as u64) as usize]
        };
        self.input[self.at] = input.map(|x| if x.is_finite() { x.clamp(-4., 4.) } else { 0. });
        self.at += 1;
        self.frames += 1;
        if self.at == h {
            if use_worker {
                let w = self.worker.as_ref().unwrap();
                let hop = Input {
                    audio: self.input,
                    settings,
                    index: self.input_index,
                    epoch: self.epoch,
                };
                if w.mail.input.push(hop).is_err() {
                    self.meter.underruns.fetch_add(1, Ordering::Relaxed);
                }
                w.thread.as_ref().unwrap().thread().unpark();
            } else {
                if self.direct_epoch != self.epoch {
                    self.direct.restart(settings);
                    self.direct_epoch = self.epoch;
                    self.direct_reset = settings.reset;
                } else if self.direct_reset != settings.reset {
                    self.direct.reset_model();
                    self.direct_reset = settings.reset;
                }
                self.direct.process_hop(
                    &self.input,
                    settings,
                    &mut self.queued[self.input_index as usize % QUEUED_HOPS],
                );
                self.meter.publish(self.direct.meter);
            }
            self.input_index += 1;
            self.at = 0;
        }
        result
    }
}
/// Small causal alignment delay. Clearing invalidates old frames without
/// touching the whole backing allocation on the audio thread.
pub struct Delay {
    data: Box<[Stereo]>,
    write: usize,
    valid: usize,
}
impl Delay {
    pub fn new(maximum: usize) -> Self {
        Self {
            data: vec![[0.; 2]; maximum + 1].into_boxed_slice(),
            write: 0,
            valid: 0,
        }
    }
    pub fn clear(&mut self) {
        self.write = 0;
        self.valid = 0;
    }
    pub fn frame(&mut self, input: Stereo, delay: usize) -> Stereo {
        assert!(delay < self.data.len());
        self.data[self.write] = input;
        let output = if delay <= self.valid {
            self.data[(self.write + self.data.len() - delay) % self.data.len()]
        } else {
            [0.; 2]
        };
        self.write = (self.write + 1) % self.data.len();
        self.valid = (self.valid + 1).min(self.data.len());
        output
    }
}
#[cfg(test)]
fn surprise_route_latency(selected: [bool; 2], order: u8) -> usize {
    let a = usize::from(selected[0]) * WORKER_LATENCY;
    let b = usize::from(selected[1]) * WORKER_LATENCY;
    if order == 0 {
        a.max(b)
    } else {
        a + b
    }
}
/// One adaptive model per physical filter bus. Classic callers retain their
/// original implementation; this path aligns only graphs containing Surprise.
pub struct Rack {
    processors: [Box<Processor>; 2],
    delays: [Delay; 4],
    signature: Option<([bool; 2], u8, [Kind; 2], [Window; 2])>,
    fs: f64,
    maximum_block: usize,
}
// Keep construction of each bus in its own frame. A DAW may activate
// the entire nested rack on a thread with just 1 MiB of stack. Boxing the
// completed array would still require both temporary processors at once.
#[inline(never)]
fn make_processor(fs: f64, offline: bool, maximum_block: usize, meter: Arc<MeterBus>) -> Box<Processor> {
    Box::new(Processor::with_maximum_block(fs, offline, maximum_block, meter))
}

impl Rack {
    pub fn new(fs: f64, offline: bool, meters: [Arc<MeterBus>; 2]) -> Self {
        Self::with_maximum_block(fs, offline, HOP, meters)
    }
    pub fn with_maximum_block(
        fs: f64,
        offline: bool,
        maximum_block: usize,
        meters: [Arc<MeterBus>; 2],
    ) -> Self {
        Self {
            processors: meters.map(|meter| make_processor(fs, offline, maximum_block, meter)),
            delays: std::array::from_fn(|_| Delay::new(MAX_LATENCY)),
            signature: None,
            fs,
            maximum_block,
        }
    }
    pub fn latency_samples_with_windows(
        &self,
        kinds: [Option<Kind>; 2],
        windows: [Window; 2],
        order: u8,
    ) -> usize {
        let d = std::array::from_fn::<_, 2, _>(|i| {
            kinds[i].map_or(0, |k| {
                kind_latency_window(k, windows[i], self.fs, self.maximum_block)
            })
        });
        if order == 0 {
            d[0].max(d[1])
        } else {
            d[0] + d[1]
        }
    }
    pub fn latency_samples(&self, kinds: [Option<Kind>; 2], order: u8) -> usize {
        kinds_latency(kinds, order, self.fs, self.maximum_block)
    }
    pub fn clear(&mut self) {
        for p in &mut self.processors {
            p.clear();
        }
        for d in &mut self.delays {
            d.clear();
        }
        self.signature = None;
    }
    pub fn frame<const N: usize>(
        &mut self,
        signals: [[f32; 2]; N],
        routes: [u8; N],
        order: u8,
        selected: [bool; 2],
        settings: [Settings; 2],
        mut classic: impl FnMut(usize, Stereo) -> Stereo,
    ) -> Stereo {
        let order = order.min(2);
        if self.signature
            != Some((
                selected,
                order,
                settings.map(|s| s.kind()),
                settings.map(|s| s.window),
            ))
        {
            self.clear();
            self.signature = Some((
                selected,
                order,
                settings.map(|s| s.kind()),
                settings.map(|s| s.window),
            ));
        }
        let delays = std::array::from_fn::<_, 2, _>(|i| {
            if selected[i] {
                self.processors[i].latency_for(settings[i].kind(), settings[i].window)
            } else {
                0
            }
        });
        let latency = if order == 0 {
            delays[0].max(delays[1])
        } else {
            delays[0] + delays[1]
        };
        let mut buses = [[0.; 2]; 3];
        for (signal, route) in signals.into_iter().zip(routes) {
            for ch in 0..2 {
                buses[route.min(2) as usize][ch] += if signal[ch].is_finite() {
                    signal[ch]
                } else {
                    0.
                };
            }
        }
        let direct = self.delays[0].frame(buses[0], latency);
        let mut process = |i: usize, x| {
            if selected[i] {
                self.processors[i].frame(x, settings[i])
            } else {
                classic(i, x)
            }
        };
        let filtered = match order {
            1 => {
                let a = process(0, buses[1]);
                let b = self.delays[1].frame(buses[2], delays[0]);
                process(1, [a[0] + b[0], a[1] + b[1]])
            }
            2 => {
                let b = process(1, buses[2]);
                let a = self.delays[1].frame(buses[1], delays[1]);
                process(0, [a[0] + b[0], a[1] + b[1]])
            }
            _ => {
                let a = process(0, buses[1]);
                let b = process(1, buses[2]);
                let a = self.delays[2].frame(a, latency - delays[0]);
                let b = self.delays[3].frame(b, latency - delays[1]);
                [a[0] + b[0], a[1] + b[1]]
            }
        };
        [direct[0] + filtered[0], direct[1] + filtered[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dry() -> Settings {
        let mut p = Params::default();
        p.0[7] = 0.;
        Settings {
            window: Window::default(),
            params: p,
            reset: 0,
            thermal: None,
            gravity: None,
            temporal: None,
        }
    }
    #[test]
    fn dry_is_exactly_latency_aligned_and_clear_discards_tail() {
        let mut p = Processor::new(48000., true, Arc::new(MeterBus::default()));
        for i in 0..WORKER_LATENCY + HOP * 8 {
            let x = [
                (i as f32 * 0.013).sin() * 0.2,
                (i as f32 * 0.019).cos() * 0.1,
            ];
            let y = p.frame(x, dry());
            let expected = if i < WORKER_LATENCY {
                [0.; 2]
            } else {
                let j = i - WORKER_LATENCY;
                [
                    (j as f32 * 0.013).sin() * 0.2,
                    (j as f32 * 0.019).cos() * 0.1,
                ]
            };
            assert_eq!(y, expected, "frame {i}");
        }
        p.clear();
        for _ in 0..WORKER_LATENCY + HOP * 4 {
            assert_eq!(p.frame([0.; 2], dry()), [0.; 2]);
        }
    }
    #[test]
    fn every_graph_aligns_direct_and_both_filter_buses() {
        for selected in [[true, false], [false, true], [true, true]] {
            for order in 0..3 {
                let mut rack = Rack::new(
                    48000.,
                    true,
                    std::array::from_fn(|_| Arc::new(MeterBus::default())),
                );
                let delay = surprise_route_latency(selected, order);
                for i in 0..delay + HOP * 5 {
                    let x = if i == 0 {
                        [[0.1, 0.], [0.2, 0.], [0.3, 0.]]
                    } else {
                        [[0.; 2]; 3]
                    };
                    let y = rack.frame(x, [0, 1, 2], order, selected, [dry(); 2], |_, x| x);
                    let expected = if i == delay { 0.6 } else { 0. };
                    assert!(
                        (y[0] - expected).abs() < 1e-6,
                        "{selected:?}, {order}, frame {i}: {y:?}"
                    );
                    assert_eq!(y[1], 0.);
                }
            }
        }
    }
    #[test]
    fn realtime_worker_matches_offline_without_dropping_hops() {
        let meter = Arc::new(MeterBus::default());
        let mut live = Processor::new(48000., false, meter.clone());
        let mut offline = Processor::new(48000., true, Arc::new(MeterBus::default()));
        for block in 0..45 {
            for i in 0..HOP {
                let t = (block * HOP + i) as f32;
                let x = [0.1 * (t * 0.051).sin(), 0.07 * (t * 0.071).cos()];
                let a = live.frame(x, Settings::default());
                let b = offline.frame(x, Settings::default());
                assert_eq!(a, b, "hop {block}, sample {i}");
            }
            std::thread::sleep(std::time::Duration::from_millis(11));
        }
        assert_eq!(meter.underruns.load(Ordering::Relaxed), 0);
    }
}

#[cfg(test)]
mod thermal_tests {
    use super::*;
    fn dry() -> Settings {
        let mut p = thermal_dsp::Params::default();
        p.0[7] = 0.;
        Settings::thermal(p, 0)
    }
    #[test]
    fn thermal_and_mixed_graphs_are_exactly_aligned() {
        for order in 0..3 {
            for thermal in [[true, false], [false, true], [true, true]] {
                let mut rack = Rack::new(
                    48000.,
                    true,
                    std::array::from_fn(|_| Arc::new(MeterBus::default())),
                );
                let settings = thermal.map(|t| {
                    if t {
                        dry()
                    } else {
                        let mut s = Settings::default();
                        s.bypass();
                        s
                    }
                });
                let delay = rack.latency_samples(settings.map(|s| Some(s.kind())), order);
                for i in 0..delay + HOP * 4 {
                    let signals = if i == 0 {
                        [[0.1, 0.], [0.2, 0.], [0.3, 0.]]
                    } else {
                        [[0.; 2]; 3]
                    };
                    let y = rack.frame(signals, [0, 1, 2], order, [true, true], settings, |_, x| x);
                    assert!(
                        (y[0] - if i == delay { 0.6 } else { 0. }).abs() < 1e-6,
                        "{order}, {thermal:?}, {i}: {y:?}"
                    );
                    assert_eq!(y[1], 0.);
                }
            }
        }
    }
    #[test]
    fn thermal_inline_matches_offline() {
        let meter = Arc::new(MeterBus::default());
        let mut live = Processor::new(48000., false, meter.clone());
        let mut offline = Processor::new(48000., true, Arc::new(MeterBus::default()));
        for block in 0..48 {
            let p = Settings::thermal(
                thermal_dsp::PRESETS[(block / 12) % 4],
                if block > 30 { 1 } else { 0 },
            );
            for i in 0..HOP {
                let t = (block * HOP + i) as f32;
                let x = [0.1 * (t * 0.051).sin(), 0.07 * (t * 0.071).cos()];
                assert_eq!(
                    live.frame(x, p),
                    offline.frame(x, p),
                    "hop {block}, frame {i}"
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(11));
        }
        assert_eq!(meter.underruns.load(Ordering::Relaxed), 0);
    }
}

#[cfg(test)]
mod gravity_tests {
    use super::*;
    fn settings(kind: usize, dry: bool) -> Settings {
        let mut s = match kind {
            1 => Settings::thermal(thermal_dsp::Params::default(), 0),
            3 => Settings::temporal(temporal_dsp::Params::default()),
            2 => Settings::gravity(gravity_dsp::Params::default()),
            _ => Settings::default(),
        };
        if dry {
            s.bypass();
        }
        s
    }
    #[test]
    fn every_pair_of_spectral_laws_is_aligned_in_all_orders() {
        for a in 0..4 {
            for b in 0..4 {
                for order in 0..3 {
                    let mut rack = Rack::new(
                        48000.,
                        true,
                        std::array::from_fn(|_| Arc::new(MeterBus::default())),
                    );
                    let delay = rack.latency_samples(
                        [
                            Some(settings(a, true).kind()),
                            Some(settings(b, true).kind()),
                        ],
                        order,
                    );
                    for i in 0..delay + HOP * 4 {
                        let x = if i == 0 {
                            [[0.1, 0.], [0.2, 0.], [0.3, 0.]]
                        } else {
                            [[0.; 2]; 3]
                        };
                        let y = rack.frame(
                            x,
                            [0, 1, 2],
                            order,
                            [true, true],
                            [settings(a, true), settings(b, true)],
                            |_, x| x,
                        );
                        assert!(
                            (y[0] - if i == delay { 0.6 } else { 0. }).abs() < 1e-6,
                            "{a}, {b}, {order}, frame {i}: {y:?}"
                        );
                        assert_eq!(y[1], 0.);
                    }
                }
            }
        }
    }
    #[test]
    fn gravity_inline_matches_offline() {
        let meter = Arc::new(MeterBus::default());
        let mut live = Processor::new(48000., false, meter.clone());
        let mut offline = Processor::new(48000., true, Arc::new(MeterBus::default()));
        for block in 0..48 {
            let p = Settings::gravity(gravity_dsp::PRESETS[(block / 12) % 4]);
            for i in 0..HOP {
                let t = (block * HOP + i) as f32;
                let x = [0.1 * (t * 0.051).sin(), 0.07 * (t * 0.071).cos()];
                assert_eq!(live.frame(x, p), offline.frame(x, p));
            }
            std::thread::sleep(std::time::Duration::from_millis(11));
        }
        assert_eq!(meter.underruns.load(Ordering::Relaxed), 0);
    }
}

#[cfg(test)]
mod temporal_tests {
    use super::*;
    #[test]
    fn temporal_inline_matches_offline() {
        let meter = Arc::new(MeterBus::default());
        let mut live = Processor::new(48000., false, meter.clone());
        let mut offline = Processor::new(48000., true, Arc::new(MeterBus::default()));
        for block in 0..96 {
            let p = Settings::temporal(temporal_dsp::PRESETS[(block / 24) % 4]);
            for i in 0..HOP {
                let t = (block * HOP + i) as f32;
                let x = [0.1 * (t * 0.051).sin(), 0.07 * (t * 0.071).cos()];
                assert_eq!(
                    live.frame(x, p),
                    offline.frame(x, p),
                    "hop {block}, sample {i}"
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(11));
        }
        assert_eq!(meter.underruns.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn intentional_wet_delay_remains_beyond_fixed_host_latency() {
        let mut p = temporal_dsp::PRESETS[0];
        p.0[0] = 0.3;
        p.0[1] = 1.;
        p.0[2] = 0.;
        p.0[3] = 0.;
        p.0[4] = 0.;
        p.0[5] = 0.;
        p.0[8] = 0.;
        let settings = Settings::temporal(p);
        let mut processor = Processor::new(48000., true, Arc::new(MeterBus::default()));
        let mut late = 0f64;
        for i in 0..24000 {
            let x = if i < 2400 {
                [
                    0.2 * (std::f32::consts::TAU * 100. * i as f32 / 48000.).sin(),
                    0.,
                ]
            } else {
                [0.; 2]
            };
            let y = processor.frame(x, settings);
            if i > WORKER_LATENCY + 2400 {
                late += (y[0] as f64).powi(2);
            }
        }
        assert!(late > 1.);
    }
}

#[cfg(test)]
mod lower_latency_tests {
    use super::*;
    #[test]
    fn impulse_delay_matches_each_laws_schedule() {
        assert_eq!(WORKER_LATENCY, 2560);
        for kind in 0..4 {
            let mut s = match kind {
                1 => Settings::thermal(thermal_dsp::Params::default(), 0),
                2 => Settings::gravity(gravity_dsp::Params::default()),
                3 => Settings::temporal(temporal_dsp::Params::default()),
                _ => Settings::default(),
            };
            s.bypass();
            let mut p = Processor::new(48000., true, Arc::new(MeterBus::default()));
            let mut hits = Vec::new();
            for i in 0..4096 {
                let y = p.frame(if i == 0 { [0.25, -0.125] } else { [0.; 2] }, s);
                if y != [0.; 2] {
                    hits.push((i, y));
                }
            }
            let expected = if kind == 0 { 2560 } else { 2048 };
            assert_eq!(hits, vec![(expected, [0.25, -0.125])]);
        }
    }
    #[test]
    fn large_live_callbacks_use_the_preallocated_direct_core() {
        for kind in 0..4 {
            let s = match kind {
                1 => Settings::thermal(thermal_dsp::PRESETS[3], 0),
                2 => Settings::gravity(gravity_dsp::PRESETS[2]),
                3 => Settings::temporal(temporal_dsp::PRESETS[3]),
                _ => Settings::default(),
            };
            let mut live =
                Processor::with_maximum_block(48000., false, 4096, Arc::new(MeterBus::default()));
            let mut reference =
                Processor::with_maximum_block(48000., true, 4096, Arc::new(MeterBus::default()));
            assert!(live.worker.is_none());
            assert!(live.is_inline(s.kind()));
            for i in 0..16384 {
                let x = [
                    0.1 * (i as f32 * 0.051).sin(),
                    -0.07 * (i as f32 * 0.071).cos(),
                ];
                assert_eq!(live.frame(x, s), reference.frame(x, s));
            }
        }
    }
    #[test]
    #[ignore = "wall-clock scheduling stress; run alone with --ignored --nocapture"]
    fn mixed_schedules_meet_callback_deadlines_with_full_history() {
        let count = 1450 * HOP;
        let mut seed = 18u64;
        let mut input = Vec::with_capacity(count);
        for _ in 0..count {
            let x = std::array::from_fn(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                (((seed >> 32) as u32 as f64 / u32::MAX as f64 - 0.5) * 0.2) as f32
            });
            input.push(x);
        }
        let settings: [Settings; 8] = std::array::from_fn(|i| {
            let mut s = if i < 4 {
                Settings {
                    params: PRESETS[1],
                    ..Settings::default()
                }
            } else {
                Settings::temporal(temporal_dsp::PRESETS[3])
            };
            s.window = Window::Small;
            s
        });
        let expected: Vec<Vec<Stereo>> = (0..8)
            .map(|i| {
                let mut p = Processor::new(48000., true, Arc::new(MeterBus::default()));
                input.iter().map(|x| p.frame(*x, settings[i])).collect()
            })
            .collect();
        let meters: [Arc<MeterBus>; 8] = std::array::from_fn(|_| Arc::new(MeterBus::default()));
        let mut live: Vec<Processor> = (0..8)
            .map(|i| Processor::with_maximum_block(48000., false, 512, meters[i].clone()))
            .collect();
        configure_worker_priority();
        let mut deadline = std::time::Instant::now();
        let mut maximum_callback_lateness = std::time::Duration::ZERO;
        let mut frame = 0;
        let mut errors = 0usize;
        let mut first = None;
        while frame < count {
            if let Some(wait) = deadline.checked_duration_since(std::time::Instant::now()) {
                if wait > std::time::Duration::from_micros(100) {
                    std::thread::sleep(wait - std::time::Duration::from_micros(100));
                }
                while std::time::Instant::now() < deadline {
                    std::hint::spin_loop();
                }
            }
            let callback_started = std::time::Instant::now();
            maximum_callback_lateness = maximum_callback_lateness
                .max(std::time::Instant::now().saturating_duration_since(deadline));
            let n = [128, 256, 512][(frame / HOP) % 3].min(count - frame);
            for j in frame..frame + n {
                for i in 0..8 {
                    let y = live[i].frame(input[j], settings[i]);
                    if y != expected[i][j] {
                        errors += 1;
                        if first.is_none() {
                            first = Some((j, i));
                        }
                    }
                }
            }
            frame += n;
            // A delayed test-driver timer must not compress subsequent audio
            // periods into an artificial zero-time burst.
            deadline = callback_started + std::time::Duration::from_secs_f64(n as f64 / 48000.);
        }
        eprintln!(
            "Maximum simulated callback lateness: {:?}",
            maximum_callback_lateness
        );
        let late: Vec<_> = meters
            .iter()
            .map(|m| m.underruns.load(Ordering::Relaxed))
            .collect();
        eprintln!("4 workers + 4 inline Temporal / 128–512-frame callbacks / 15.5s noise: late hops {late:?}, mismatched frames {errors}, first {first:?}");
        assert_eq!(late, vec![0; 8]);
        assert_eq!(errors, 0);
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;
    fn settings(kind: Kind) -> Settings {
        match kind {
            Kind::Surprise => Settings::default(),
            Kind::Thermal => Settings::thermal(thermal_dsp::Params::default(), 0),
            Kind::Gravity => Settings::gravity(gravity_dsp::Params::default()),
            Kind::Temporal => Settings::temporal(temporal_dsp::Params::default()),
        }
    }
    #[test]
    fn budgets_are_specific_to_law_sample_rate_and_host_buffer() {
        for (kind, block, direct) in [
            (Kind::Surprise, 128, false),
            (Kind::Thermal, 128, true),
            (Kind::Gravity, 64, true),
            (Kind::Temporal, 128, true),
            (Kind::Temporal, 64, false),
            (Kind::Thermal, 64, false),
            (Kind::Gravity, 32, false),
            (Kind::Surprise, 2048, true),
        ] {
            let meter = Arc::new(MeterBus::default());
            let p = Processor::with_maximum_block(48000., false, block, meter.clone());
            assert_eq!(p.is_inline(kind), direct);
            let latency = if direct { 2048 } else { 2560 };
            assert_eq!(p.latency_samples(kind), latency);
            assert!((meter.latency_ms(kind).unwrap() - latency as f32 / 48.).abs() < 1e-5);
            assert_eq!(p.uses_worker(kind, Window::Original), !direct);
        }
        assert_eq!(kind_latency(Kind::Temporal, 96000., 128), 2560);
        assert_eq!(kind_latency(Kind::Temporal, 96000., 256), 2048);
        assert_eq!(kind_latency(Kind::Gravity, 96000., 128), 2048);
    }
    #[test]
    fn impulse_measurement_and_reset_cover_every_execution_plan() {
        for block in [32, 64, 128, 512, 2048] {
            for kind in [Kind::Surprise, Kind::Thermal, Kind::Gravity, Kind::Temporal] {
                let mut s = settings(kind);
                s.bypass();
                let mut p = Processor::with_maximum_block(
                    48000.,
                    true,
                    block,
                    Arc::new(MeterBus::default()),
                );
                let delay = p.latency_samples(kind);
                let mut hits = Vec::new();
                for frame in 0..4096 {
                    let y = p.frame(if frame == 0 { [0.25, -0.125] } else { [0.; 2] }, s);
                    if y != [0.; 2] {
                        hits.push((frame, y));
                    }
                }
                assert_eq!(hits, vec![(delay, [0.25, -0.125])]);
                p.clear();
                for _ in 0..4096 {
                    assert_eq!(p.frame([0.; 2], s), [0.; 2]);
                }
            }
        }
    }
    #[test]
    fn changing_law_switches_schedules_without_replaying_old_state() {
        let mut p = Processor::new(48000., true, Arc::new(MeterBus::default()));
        for kind in [
            Kind::Surprise,
            Kind::Gravity,
            Kind::Temporal,
            Kind::Thermal,
            Kind::Surprise,
        ] {
            let mut s = settings(kind);
            s.bypass();
            let delay = p.latency_samples(kind);
            for i in 0..4096 {
                let y = p.frame(if i == 0 { [0.2, -0.1] } else { [0.; 2] }, s);
                assert_eq!(
                    y,
                    if i == delay { [0.2, -0.1] } else { [0.; 2] },
                    "{kind:?}, frame {i}"
                );
            }
        }
    }
    #[test]
    fn mixed_routes_are_aligned_under_small_and_large_host_plans() {
        for block in [32, 64, 128, 2048] {
            for order in 0..3 {
                for kinds in [
                    [Kind::Surprise, Kind::Temporal],
                    [Kind::Gravity, Kind::Thermal],
                ] {
                    let mut rack = Rack::with_maximum_block(
                        48000.,
                        true,
                        block,
                        std::array::from_fn(|_| Arc::new(MeterBus::default())),
                    );
                    let mut s = kinds.map(settings);
                    for p in &mut s {
                        p.bypass();
                    }
                    let delay = rack.latency_samples(kinds.map(Some), order);
                    for i in 0..delay + 512 {
                        let x = if i == 0 {
                            [[0.1, 0.], [0.2, 0.], [0.3, 0.]]
                        } else {
                            [[0.; 2]; 3]
                        };
                        let y = rack.frame(x, [0, 1, 2], order, [true, true], s, |_, x| x);
                        assert!(
                            (y[0] - if i == delay { 0.6 } else { 0. }).abs() < 1e-6,
                            "block {block}, order {order}, {kinds:?}, frame {i}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod worker_plan_tests {
    use super::*;
    #[test]
    fn all_small_buffer_worker_plans_match_their_offline_reference() {
        for kind in [Kind::Surprise, Kind::Thermal, Kind::Gravity, Kind::Temporal] {
            let settings = match kind {
                Kind::Surprise => Settings::default(),
                Kind::Thermal => Settings::thermal(thermal_dsp::PRESETS[3], 0),
                Kind::Gravity => Settings::gravity(gravity_dsp::PRESETS[1]),
                Kind::Temporal => Settings::temporal(temporal_dsp::PRESETS[3]),
            };
            let meter = Arc::new(MeterBus::default());
            let mut live = Processor::with_maximum_block(48000., false, 32, meter.clone());
            let mut offline =
                Processor::with_maximum_block(48000., true, 32, Arc::new(MeterBus::default()));
            assert!(live.uses_worker(kind, Window::Original));
            for hop in 0..40 {
                for i in 0..HOP {
                    let t = (hop * HOP + i) as f32;
                    let x = [0.13 * (t * 0.13).sin(), -0.12 * (t * 0.07).cos()];
                    assert_eq!(
                        live.frame(x, settings),
                        offline.frame(x, settings),
                        "{kind:?}, hop {hop}, frame {i}"
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(11));
            }
            assert_eq!(meter.underruns.load(Ordering::Relaxed), 0);
        }
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    fn settings(kind: Kind, window: Window) -> Settings {
        let mut s = match kind {
            Kind::Surprise => Settings {
                params: PRESETS[0],
                ..Settings::default()
            },
            Kind::Thermal => Settings::thermal(thermal_dsp::PRESETS[0], 0),
            Kind::Gravity => Settings::gravity(gravity_dsp::PRESETS[0]),
            Kind::Temporal => Settings::temporal(temporal_dsp::PRESETS[0]),
        };
        s.window = window;
        s
    }
    const KINDS: [Kind; 4] = [Kind::Surprise, Kind::Thermal, Kind::Gravity, Kind::Temporal];
    const WINDOWS: [Window; 3] = [Window::Small, Window::Medium, Window::Original];
    fn neutral(s: &mut Settings) {
        s.params.0[0] = 0.;
        s.params.0[8] = 0.;
        if let Some(p) = &mut s.thermal {
            p.0[3] = 0.;
            p.0[5] = 0.;
            p.0[6] = 0.;
            p.0[8] = 0.;
        }
        if let Some(p) = &mut s.gravity {
            p.0[1] = 0.;
            p.0[7] = 0.;
        }
        if let Some(p) = &mut s.temporal {
            p.0[1] = 0.;
            p.0[5] = 0.;
            p.0[8] = 0.;
        }
    }
    #[test]
    fn selectable_windows_match_source_algorithms_with_preset_changes() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("reference/windows");
        let decode = |path: std::path::PathBuf| -> Vec<Stereo> {
            std::fs::read(path)
                .unwrap()
                .chunks_exact(8)
                .map(|v| {
                    [
                        f32::from_le_bytes(v[..4].try_into().unwrap()),
                        f32::from_le_bytes(v[4..].try_into().unwrap()),
                    ]
                })
                .collect()
        };
        let x = decode(folder.join("input.f32le"));
        for kind in KINDS {
            for window in [Window::Small, Window::Medium] {
                let name = match kind {
                    Kind::Surprise => "surprise",
                    Kind::Thermal => "thermal",
                    Kind::Gravity => "gravity",
                    Kind::Temporal => "temporal",
                };
                let expected = decode(folder.join(format!("{name}-{}.f32le", window.samples())));
                let mut engine = Engine::new(48000., 15);
                let initial = settings(kind, window);
                engine.restart(initial);
                let h = window.hop();
                let mut actual = [[0.; 2]; HOP];
                let mut block = [[0.; 2]; HOP];
                let mut maximum = 0f32;
                let mut first_bad = None;
                for (hop, chunk) in x.chunks_exact(h).enumerate() {
                    block[..h].copy_from_slice(chunk);
                    let mut s = initial;
                    let preset = (hop * h / 12288) % 4;
                    match kind {
                        Kind::Surprise => s.params = PRESETS[preset],
                        Kind::Thermal => s.thermal = Some(thermal_dsp::PRESETS[preset]),
                        Kind::Gravity => s.gravity = Some(gravity_dsp::PRESETS[preset]),
                        Kind::Temporal => s.temporal = Some(temporal_dsp::PRESETS[preset]),
                    }
                    engine.process_hop(&block, s, &mut actual);
                    for i in 0..h {
                        for ch in 0..2 {
                            let error = (actual[i][ch] - expected[hop * h + i][ch]).abs();
                            maximum = maximum.max(error);
                            if error > 2e-6 && first_bad.is_none() {
                                first_bad =
                                    Some((hop, i, ch, actual[i][ch], expected[hop * h + i][ch]));
                            }
                        }
                    }
                }
                eprintln!(
                    "{name} {} maximum source error {maximum:e}, first {first_bad:?}",
                    window.samples()
                );
                assert!(
                    maximum < 2e-6,
                    "{name} {} source error {maximum:e}",
                    window.samples()
                );
            }
        }
    }
    #[test]
    fn every_window_has_measured_dry_and_neutral_latency_at_both_rates() {
        for fs in [44100., 48000.] {
            for maximum in [32, 128, 512, 1024, 2048] {
                for kind in KINDS {
                    for window in WINDOWS {
                        for dry in [true, false] {
                            let meter = Arc::new(MeterBus::default());
                            let mut processor =
                                Processor::with_maximum_block(fs, true, maximum, meter.clone());
                            let latency = kind_latency_window(kind, window, fs, maximum);
                            let mut s = settings(kind, window);
                            neutral(&mut s);
                            if dry {
                                s.bypass();
                            }
                            for i in 0..latency + window.samples() * 2 {
                                let x = if i == 0 { [0.2, -0.1] } else { [0.; 2] };
                                let y = processor.frame(x, s);
                                let expected = if i == latency { [0.2, -0.1] } else { [0.; 2] };
                                for ch in 0..2 {
                                    assert!((y[ch]-expected[ch]).abs()<2e-6,"{kind:?} {window:?} {fs} max {maximum} dry {dry} frame {i}: {y:?}");
                                }
                            }
                            assert!(
                                (meter.latency_ms_for(kind, window).unwrap()
                                    - latency as f32 * 1000. / fs as f32)
                                    .abs()
                                    < 1e-4
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn switching_windows_clears_old_history_and_reuses_storage() {
        let mut engine = Engine::new(48000., 15);
        let mut p = Processor::new(48000., true, Arc::new(MeterBus::default()));
        for kind in KINDS {
            for window in [
                Window::Small,
                Window::Original,
                Window::Medium,
                Window::Small,
                Window::Original,
            ] {
                let mut s = settings(kind, window);
                s.bypass();
                for _ in 0..window.samples() * 2 {
                    p.frame([0.2, -0.1], s);
                }
                let next = if window == Window::Small {
                    Window::Medium
                } else {
                    Window::Small
                };
                s.window = next;
                for _ in 0..kind_latency_window(kind, next, 48000., HOP) + next.samples() {
                    assert_eq!(p.frame([0.; 2], s), [0.; 2]);
                }
                engine.restart(s);
                let output = &mut [[0.; 2]; HOP];
                engine.process_hop(&[[0.; 2]; HOP], s, output);
                // All allocations have maximum capacity from setup; resizing never grows them.
                match kind {
                    Kind::Surprise => {
                        assert!(engine.prediction.as_ref().unwrap().history.capacity() >= FFT)
                    }
                    _ => {}
                }
            }
        }
    }
    #[test]
    fn mixed_window_serial_and_parallel_routing_aligns_every_bus() {
        for order in 0..3 {
            for windows in [
                [Window::Small, Window::Medium],
                [Window::Original, Window::Small],
            ] {
                let kinds = [Some(Kind::Gravity), Some(Kind::Temporal)];
                let mut s = [
                    settings(Kind::Gravity, windows[0]),
                    settings(Kind::Temporal, windows[1]),
                ];
                for s in &mut s {
                    s.bypass();
                }
                let mut rack = Rack::with_maximum_block(
                    48000.,
                    true,
                    128,
                    std::array::from_fn(|_| Arc::new(MeterBus::default())),
                );
                let latency = rack.latency_samples_with_windows(kinds, windows, order);
                for i in 0..latency + 2048 {
                    let x = if i == 0 { [0.1, -0.05] } else { [0.; 2] };
                    let y = rack.frame([x, x, x], [0, 1, 2], order, [true, true], s, |_, v| v);
                    let expected = if i == latency { [0.3, -0.15] } else { [0.; 2] };
                    for ch in 0..2 {
                        assert!(
                            (y[ch] - expected[ch]).abs() < 1e-6,
                            "order {order} {windows:?} frame {i} {y:?}"
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn worker_windows_match_offline_with_short_hops_and_bounded_headroom() {
        for kind in KINDS {
            for window in [Window::Small, Window::Medium] {
                let meter = Arc::new(MeterBus::default());
                let mut live = Processor::with_maximum_block(48000., false, 32, meter.clone());
                let mut offline =
                    Processor::with_maximum_block(48000., true, 32, Arc::new(MeterBus::default()));
                let mut s = settings(kind, window);
                s.bypass();
                for hop in 0..36 {
                    for i in 0..window.hop() {
                        let x = [0.1 * ((hop * window.hop() + i) as f32 * 0.13).sin(), 0.];
                        assert_eq!(
                            live.frame(x, s),
                            offline.frame(x, s),
                            "{kind:?} {window:?} hop {hop}"
                        );
                    }
                    std::thread::sleep(std::time::Duration::from_millis(4));
                }
                assert_eq!(
                    meter.underruns.load(Ordering::Relaxed),
                    0,
                    "{kind:?} {window:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod allocation_tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    thread_local! {
        static TRACK:Cell<bool>=const{Cell::new(false)};
        static ALLOCATIONS:Cell<usize>=const{Cell::new(0)};
    }
    struct Counting;
    #[global_allocator]
    static ALLOCATOR: Counting = Counting;
    fn count() {
        TRACK.with(|track| {
            if track.get() {
                ALLOCATIONS.with(|n| n.set(n.get() + 1));
            }
        });
    }
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            count();
            System.alloc(l)
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            count();
            System.alloc_zeroed(l)
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            count();
            System.realloc(p, l, n)
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            System.dealloc(p, l)
        }
    }
    #[test]
    fn window_changes_and_processing_allocate_nothing_after_setup() {
        let mut engine = Engine::new(48000., 15);
        let x = std::array::from_fn(|i| {
            [
                0.12 * (i as f32 * 0.13).sin(),
                -0.08 * (i as f32 * 0.17).cos(),
            ]
        });
        let mut y = [[0.; 2]; HOP];
        ALLOCATIONS.with(|n| n.set(0));
        TRACK.with(|v| v.set(true));
        for _ in 0..2 {
            for kind in [Kind::Surprise, Kind::Thermal, Kind::Gravity, Kind::Temporal] {
                for window in [
                    Window::Small,
                    Window::Original,
                    Window::Medium,
                    Window::Original,
                ] {
                    let mut s = match kind {
                        Kind::Surprise => Settings::default(),
                        Kind::Thermal => Settings::thermal(Default::default(), 0),
                        Kind::Gravity => Settings::gravity(Default::default()),
                        Kind::Temporal => Settings::temporal(Default::default()),
                    };
                    s.window = window;
                    engine.restart(s);
                    for _ in 0..120 {
                        engine.process_hop(&x, s, &mut y);
                    }
                }
            }
        }
        TRACK.with(|v| v.set(false));
        assert_eq!(ALLOCATIONS.with(|n| n.get()), 0);
    }
}
