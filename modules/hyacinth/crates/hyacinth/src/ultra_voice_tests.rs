use super::*;
use egui::{Pos2, Shape};
use std::sync::Mutex;

#[derive(Default)]
struct Host(Mutex<Vec<(ParamPtr, f32)>>);

impl GuiContext for Host {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn request_resize(&self) -> bool {
        true
    }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
    unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, value: f32) {
        self.0.lock().unwrap().push((param, value));
    }
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
    fn get_state(&self) -> PluginState {
        PluginState {
            version: "test".into(),
            params: Default::default(),
            fields: Default::default(),
        }
    }
    fn set_state(&self, _: PluginState) {}
}

struct Harness {
    ctx: egui::Context,
    panel: EmbeddedHyacinthUltraPanel,
    host: Arc<Host>,
    output: egui::FullOutput,
    time: f64,
}

impl Harness {
    fn new() -> Self {
        let mut h = Self {
            ctx: Default::default(),
            panel: EmbeddedHyacinthUltraPanel::new(
                Arc::default(),
                std::array::from_fn(|_| Arc::default()),
            ),
            host: Arc::default(),
            output: Default::default(),
            time: 0.,
        };
        h.panel.deck = Deck::Routing;
        h.frame(Pos2::ZERO, None);
        h.frame(Pos2::ZERO, None);
        h
    }
    fn frame(&mut self, position: Pos2, pressed: Option<bool>) {
        let mut events = vec![egui::Event::PointerMoved(position)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let host: Arc<dyn GuiContext> = self.host.clone();
        self.output = self.ctx.run(
            egui::RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::from(CANVAS))),
                max_texture_side: Some(4096),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| self.panel.draw(ui, Some(&host), "h1_"));
            },
        );
        self.time += 1. / 60.;
    }
    fn click(&mut self, position: Pos2) {
        for pressed in [None, Some(true), Some(false), None] {
            self.frame(position, pressed);
        }
    }
    fn labels(&self, value: &str) -> Vec<Pos2> {
        self.output
            .shapes
            .iter()
            .filter_map(|shape| {
                let Shape::Text(text) = &shape.shape else {
                    return None;
                };
                (text.galley.text() == value).then_some(text.pos + text.galley.size() / 2.)
            })
            .collect()
    }
}

#[test]
fn oscillator_routing_exposes_independent_voice_limits() {
    let mut h = Harness::new();
    let selectors: Vec<_> = h
        .labels("8 voices")
        .into_iter()
        .filter(|point| point.y > 747.)
        .collect();
    assert_eq!(
        selectors.len(),
        3,
        "Each oscillator must expose a voice selector in its routing card"
    );
    assert!(selectors.iter().all(|point| point.y < 950.));
    h.click(selectors[1]);
    let mono = h.labels("1 (Mono)");
    assert_eq!(mono.len(), 1);
    h.click(mono[0]);
    let edits = h.host.0.lock().unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].0, h.panel.controls.engine(1).voices.as_ptr());
    assert!((edits[0].1 - h.panel.controls.engine(1).voices.preview_normalized(1)).abs() < 1e-6);
}

#[test]
fn selected_engine_keeps_its_voice_control_in_the_visible_faceplate() {
    let h = Harness::new();
    let selectors: Vec<_> = h
        .labels("8 voices")
        .into_iter()
        .filter(|point| point.y < 747.)
        .collect();
    assert_eq!(selectors.len(), 1);
    assert!(selectors[0].x < 430. && selectors[0].y < 250.);
}

#[test]
fn master_readout_tracks_audio_gain_without_writing_the_base_parameter() {
    let mut h = Harness::new();
    let base = h.panel.controls.master.value();
    for (value, label) in [(0.25_f32, "Applied 25%"), (1.2, "Applied 120%")] {
        h.panel.displays[0]
            .ultra_master_level
            .store(value.to_bits(), Ordering::Relaxed);
        h.frame(Pos2::ZERO, None);
        assert_eq!(h.labels(label).len(), 1);
        assert_eq!(h.panel.controls.master.value(), base);
        assert!(h.host.0.lock().unwrap().is_empty());
    }
}
