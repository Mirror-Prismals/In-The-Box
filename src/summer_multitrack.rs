//! In-process relay transport. DSP and summing live in the master.
use super::*;
use crate::real_summer::{RealSummerAudio, RealSummerControls, RealSummerMeters, StereoDelay};
use std::sync::{atomic::AtomicU64, Mutex, OnceLock, Weak};
const LANES: usize = 16;
const LAYOUT: &[AudioIOLayout] = &[AudioIOLayout {
    main_input_channels: NonZeroU32::new(2),
    main_output_channels: NonZeroU32::new(2),
    ..AudioIOLayout::const_default()
}];

#[derive(Params)]
struct Source {
    #[persist = "relay_identity"]
    id: AtomicU64,
}
struct Block {
    samples: Vec<[f32; 2]>,
    len: usize,
    write: usize,
    last_block: usize,
    pos: Option<i64>,
    serial: u64,
    rate: f32,
}
impl Block {
    fn publish(&mut self, left: &[f32], right: &[f32], pos: Option<i64>) {
        let capacity = self.samples.len();
        if left.len() > capacity || capacity == 0 {
            self.len = 0;
            return;
        }
        if pos != self.pos.and_then(|p| p.checked_add(self.last_block as i64)) {
            self.len = 0;
        }
        for (&l, &r) in left.iter().zip(right) {
            self.samples[self.write] = [l, r];
            self.write = (self.write + 1) % capacity;
        }
        self.len = (self.len + left.len()).min(capacity);
        self.pos = pos;
        self.last_block = left.len();
        self.serial = self.serial.wrapping_add(1);
    }
    fn read(&self, pos: Option<i64>, out: &mut [[f32; 2]], last: u64) -> bool {
        let behind = match (self.pos, pos) {
            (Some(start), Some(at)) => match start
                .checked_add(self.last_block as i64)
                .and_then(|end| end.checked_sub(at))
                .and_then(|n| usize::try_from(n).ok())
            {
                Some(n) => n,
                None => return false,
            },
            (None, None) if last != self.serial && self.last_block == out.len() => out.len(),
            _ => return false,
        };
        if last == self.serial && self.pos == pos && self.last_block == out.len() {
            return false;
        }
        if behind < out.len() || behind > self.len {
            return false;
        }
        let capacity = self.samples.len();
        let start = (capacity + self.write - behind) % capacity;
        for (i, x) in out.iter_mut().enumerate() {
            *x = self.samples[(start + i) % capacity];
        }
        true
    }
}
struct Feed {
    source: Arc<Source>,
    peak: AtomicU32,
    block: Mutex<Block>,
}
fn feeds() -> &'static Mutex<Vec<Weak<Feed>>> {
    static LIST: OnceLock<Mutex<Vec<Weak<Feed>>>> = OnceLock::new();
    LIST.get_or_init(Default::default)
}
pub struct Relay {
    feed: Arc<Feed>,
}
impl Default for Relay {
    fn default() -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(1);
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        let id = (time.rotate_left(13) ^ COUNT.fetch_add(1, Ordering::Relaxed)) >> 1;
        Self {
            feed: Arc::new(Feed {
                source: Arc::new(Source {
                    id: AtomicU64::new(id.max(1)),
                }),
                peak: AtomicU32::new(0),
                block: Mutex::new(Block {
                    samples: vec![],
                    len: 0,
                    write: 0,
                    last_block: 0,
                    pos: None,
                    serial: 0,
                    rate: 0.,
                }),
            }),
        }
    }
}
macro_rules! metadata {
    ($name:literal) => {
        const NAME: &'static str = $name;
        const VENDOR: &'static str = "Mirror Prismals";
        const URL: &'static str = "";
        const EMAIL: &'static str = "";
        const VERSION: &'static str = env!("CARGO_PKG_VERSION");
        const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = LAYOUT;
        type SysExMessage = ();
        type BackgroundTask = ();
    };
}
impl Plugin for Relay {
    metadata!("Real Summer Relay");
    fn params(&self) -> Arc<dyn Params> {
        self.feed.source.clone()
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        c: &BufferConfig,
        _: &mut impl InitContext<Self>,
    ) -> bool {
        let mut b = self.feed.block.lock().unwrap();
        b.samples.resize(
            (c.max_buffer_size as usize).saturating_mul(4).max(8192),
            [0.; 2],
        );
        b.rate = c.sample_rate;
        b.len = 0;
        drop(b);
        let mut list = feeds().lock().unwrap();
        list.retain(|w| w.strong_count() > 0);
        let weak = Arc::downgrade(&self.feed);
        if !list.iter().any(|w| Weak::ptr_eq(w, &weak)) {
            list.push(weak);
        }
        true
    }
    fn deactivate(&mut self) {
        let weak = Arc::downgrade(&self.feed);
        feeds().lock().unwrap().retain(|w| !Weak::ptr_eq(w, &weak));
    }
    fn reset(&mut self) {
        if let Ok(mut b) = self.feed.block.try_lock() {
            b.len = 0;
        }
    }
    fn process(
        &mut self,
        buf: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        c: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        if let Ok(mut b) = self.feed.block.try_lock() {
            let channels = buf.as_slice_immutable();
            let peak = channels
                .iter()
                .flat_map(|ch| ch.iter())
                .fold(0.0_f32, |v, x| v.max(x.abs()));
            self.feed.peak.store(peak.to_bits(), Ordering::Relaxed);
            b.publish(channels[0], channels[1], c.transport().pos_samples());
        }
        ProcessStatus::Normal
    }
}
#[derive(Params, Default)]
struct Route {
    #[persist = "source"]
    source: AtomicU64,
    #[persist = "group"]
    group: AtomicU32,
}
#[derive(Params, Default)]
struct Mix {
    #[persist = "relay_names"]
    names: Mutex<std::collections::BTreeMap<u64, String>>,
    #[nested(array)]
    routes: [Route; LANES],
    #[nested(id_prefix = "mix_a")]
    a: Arc<RealSummerControls>,
    #[nested(id_prefix = "mix_b")]
    b: Arc<RealSummerControls>,
}
impl Mix {
    fn controls(&self, g: usize) -> Arc<RealSummerControls> {
        if g == 0 {
            self.a.clone()
        } else {
            self.b.clone()
        }
    }
}
struct Lane {
    processor: RealSummerAudio,
    delay: StereoDelay,
    id: u64,
    group: usize,
    serial: u64,
}
#[derive(Default)]
pub struct Master {
    mix: Arc<Mix>,
    meters: [Arc<RealSummerMeters>; 2],
    lanes: Vec<Lane>,
    scratch: Vec<[f32; 2]>,
    rate: f32,
    latency: u32,
}
impl Plugin for Master {
    metadata!("Real Summer Multitrack");
    fn params(&self) -> Arc<dyn Params> {
        self.mix.clone()
    }
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(MixEditor {
            mix: self.mix.clone(),
            meters: self.meters.clone(),
        }))
    }
    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        c: &BufferConfig,
        ctx: &mut impl InitContext<Self>,
    ) -> bool {
        self.rate = c.sample_rate;
        self.scratch.resize(
            (c.max_buffer_size as usize).saturating_mul(4).max(8192),
            [0.; 2],
        );
        self.lanes = (0..LANES)
            .map(|_| {
                let processor =
                    RealSummerAudio::new_lane(self.mix.a.clone(), Arc::default(), self.rate);
                Lane {
                    delay: StereoDelay::new(processor.maximum_latency()),
                    processor,
                    id: 0,
                    group: 0,
                    serial: 0,
                }
            })
            .collect();
        self.latency = 0;
        ctx.set_latency_samples(0);
        true
    }
    fn reset(&mut self) {
        for l in &mut self.lanes {
            l.processor.reset();
            l.delay.reset();
            l.serial = 0;
        }
    }
    fn process(
        &mut self,
        b: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        c: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let n = b.samples();
        let pos = c.transport().pos_samples();
        let mut latency = 0;

        let mut tail = 0;
        for (l, r) in self.lanes.iter_mut().zip(&self.mix.routes) {
            let id = r.source.load(Ordering::Acquire);
            let group = r.group.load(Ordering::Acquire).min(1) as usize;
            if (l.id, l.group) != (id, group) {
                l.processor
                    .rebind(self.mix.controls(group), self.meters[group].clone());
                l.delay.reset();
                l.serial = 0;
                l.id = id;
                l.group = group;
            }
            if id != 0 {
                l.processor.begin_block();
                latency = latency.max(l.processor.latency());
                tail = tail.max(l.processor.tail_samples());
            }
        }
        if self.latency != latency as u32 {
            self.latency = latency as u32;
            c.set_latency_samples(self.latency);
        }

        let channels = b.as_slice();
        for ch in channels.iter_mut() {
            ch.fill(0.);
        }
        for l in self.lanes.iter_mut().filter(|l| l.id != 0) {
            let samples = &mut self.scratch[..n];
            samples.fill([0.; 2]);
            if let Ok(list) = feeds().try_lock() {
                let mut matches = list
                    .iter()
                    .filter_map(Weak::upgrade)
                    .filter(|f| f.source.id.load(Ordering::Acquire) == l.id);
                if let Some(f) = matches.next() {
                    if matches.next().is_none() {
                        if let Ok(block) = f.block.try_lock() {
                            if block.rate == self.rate && block.read(pos, samples, l.serial) {
                                l.serial = block.serial;
                            }
                        }
                    }
                }
            }
            for (i, x) in samples.iter().enumerate() {
                let y = l.processor.frame(*x);
                let y = l.delay.frame_at(y, latency - l.processor.latency());
                for ch in 0..2 {
                    channels[ch][i] += y[ch];
                }
            }
            l.processor.end_block();
        }
        ProcessStatus::Tail(tail)
    }
}
struct MixEditor {
    mix: Arc<Mix>,
    meters: [Arc<RealSummerMeters>; 2],
}
impl Editor for MixEditor {
    fn size(&self) -> (u32, u32) {
        (1220, 900)
    }
    fn set_scale_factor(&self, _: f32) -> bool {
        false
    }
    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn param_values_changed(&self) {}
    fn spawn(&self, parent: ParentWindowHandle, host: Arc<dyn GuiContext>) -> Box<dyn Any + Send> {
        use egui_baseview::egui;
        let mix = self.mix.clone();
        let panels: [_; 2] = std::array::from_fn(|i| {
            crate::ui::real_summer_ui::RealSummerPanel::new(mix.controls(i), self.meters[i].clone())
        });
        let mut group = 0;
        let mut routing = false;
        let window = egui_baseview::EguiWindow::open_parented(
            &parent,
            baseview::WindowOpenOptions {
                title: "Real Summer Multitrack".into(),
                size: baseview::Size::new(1220., 900.),
                scale: baseview::WindowScalePolicy::SystemScaleFactor,
            },
            Default::default(),
            (),
            |_, _, _| {},
            move |ctx, _, _| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut routing, true, "Relay inputs");
                        for (i, label) in ["Mix group 1", "Mix group 2"].iter().enumerate() {
                            if ui
                                .selectable_label(!routing && group == i, *label)
                                .clicked()
                            {
                                group = i;
                                routing = false;
                            }
                        }
                    });
                    if !routing {
                        panels[group].draw(ui, Some(&host));
                        return;
                    }
                    panels[group].draw_with_sources(
                        ui,
                        Some(&host),
                        Some(&mut |ui| {
                            let meters: std::collections::BTreeMap<_, _> = feeds()
                                .lock()
                                .unwrap()
                                .iter()
                                .filter_map(Weak::upgrade)
                                .map(|f| {
                                    (
                                        f.source.id.load(Ordering::Acquire),
                                        f32::from_bits(f.peak.load(Ordering::Relaxed)),
                                    )
                                })
                                .collect();
                            let mut ids: Vec<_> = meters.keys().copied().collect();
                            for r in &mix.routes {
                                let id = r.source.load(Ordering::Acquire);
                                if id != 0 && !ids.contains(&id) {
                                    ids.push(id);
                                }
                            }
                            ids.sort_unstable();
                            ids.dedup();
                            if ids.is_empty() {
                                ui.label("Insert Real Summer Relay on each source track.");
                            }
                            for id in ids {
                                ui.push_id(id, |ui| {
                                    ui.horizontal(|ui| {
                                        let route = mix
                                            .routes
                                            .iter()
                                            .find(|r| r.source.load(Ordering::Acquire) == id);
                                        let mut checked = route.is_some();
                                        let free = mix
                                            .routes
                                            .iter()
                                            .find(|r| r.source.load(Ordering::Acquire) == 0);
                                        if ui
                                            .add_enabled(
                                                checked || free.is_some(),
                                                egui::Checkbox::without_text(&mut checked),
                                            )
                                            .changed()
                                        {
                                            if let Some(r) = route {
                                                r.source.store(0, Ordering::Release);
                                            } else if let Some(r) = free {
                                                r.group.store(0, Ordering::Release);
                                                r.source.store(id, Ordering::Release);
                                            }
                                        }
                                        {
                                            let mut names = mix.names.lock().unwrap();
                                            let name = names.entry(id).or_insert_with(|| {
                                                format!("Relay {:06X}", id & 0xffffff)
                                            });
                                            ui.add(
                                                egui::TextEdit::singleline(name).desired_width(88.),
                                            );
                                        }
                                        if let Some(peak) = meters.get(&id) {
                                            ui.add(
                                                egui::ProgressBar::new(peak.sqrt().min(1.))
                                                    .desired_width(30.),
                                            );
                                        } else {
                                            ui.label("Offline");
                                        }
                                        if let Some(r) = route {
                                            for g in 0..2 {
                                                if ui
                                                    .selectable_label(
                                                        r.group.load(Ordering::Acquire) == g,
                                                        format!("Group {}", g + 1),
                                                    )
                                                    .clicked()
                                                {
                                                    r.group.store(g, Ordering::Release);
                                                }
                                            }
                                        }
                                    });
                                });
                            }
                        }),
                    );
                    ctx.request_repaint_after(std::time::Duration::from_millis(250));
                });
            },
        );
        Box::new(Handle {
            window,
        })
    }
}
macro_rules! formats {
    ($ty:ty,$id:literal,$clap:literal) => {
        #[cfg(feature = "vst3")]
        impl Vst3Plugin for $ty {
            const VST3_CLASS_ID: [u8; 16] = *$id;
            const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx];
        }
        #[cfg(feature = "clap")]
        impl ClapPlugin for $ty {
            const CLAP_ID: &'static str = $clap;
            const CLAP_DESCRIPTION: Option<&'static str> = None;
            const CLAP_MANUAL_URL: Option<&'static str> = None;
            const CLAP_SUPPORT_URL: Option<&'static str> = None;
            const CLAP_FEATURES: &'static [ClapFeature] =
                &[ClapFeature::AudioEffect, ClapFeature::Stereo];
        }
    };
}
formats!(Relay, b"MiraSummerRelay1", "audio.mira.real-summer-relay");
formats!(
    Master,
    b"MiraSummerMulti1",
    "audio.mira.real-summer-multitrack"
);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_across_different_block_sizes_and_discards_pre_seek_samples() {
        let mut b = Block {
            samples: vec![[0.; 2]; 8],
            len: 0,
            write: 0,
            last_block: 0,
            pos: None,
            serial: 0,
            rate: 48000.,
        };
        b.publish(&[1., 2., 3.], &[-1., -2., -3.], Some(10));
        b.publish(
            &[4., 5., 6., 7., 8., 9.],
            &[-4., -5., -6., -7., -8., -9.],
            Some(13),
        );
        let mut out = [[0.; 2]; 4];
        assert!(b.read(Some(12), &mut out, 0));
        assert_eq!(out, [[3., -3.], [4., -4.], [5., -5.], [6., -6.]]);
        assert!(!b.read(Some(10), &mut out, 0));
        b.publish(&[0.], &[0.], Some(0));
        assert!(!b.read(Some(12), &mut out, 0));
    }
}
