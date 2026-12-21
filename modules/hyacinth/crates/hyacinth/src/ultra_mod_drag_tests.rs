use super::*;
use crate::ultra_mod_drag::{destination_position, source_position};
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
        let mut harness = Self {
            ctx: Default::default(),
            panel: EmbeddedHyacinthUltraPanel::new(
                Arc::default(),
                std::array::from_fn(|_| Arc::default()),
            ),
            host: Arc::default(),
            output: Default::default(),
            time: 0.,
        };
        harness.frame(Pos2::ZERO, None);
        harness.frame(Pos2::ZERO, None);
        harness
    }

    fn frame(&mut self, pos: Pos2, pressed: Option<bool>) {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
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

    fn click(&mut self, pos: Pos2) {
        for press in [None, Some(true), Some(false), None] {
            self.frame(pos, press);
        }
    }

    fn label(&self, value: &str) -> Pos2 {
        self.output
            .shapes
            .iter()
            .find_map(|shape| {
                let Shape::Text(text) = &shape.shape else {
                    return None;
                };
                (text.galley.text() == value).then_some(text.pos + text.galley.size() / 2.)
            })
            .unwrap_or_else(|| panic!("missing {value}"))
    }

    fn drag_to(&mut self, source: usize, target: Pos2) {
        let source = source_position(&self.ctx, source).expect("visible source handle");
        self.frame(source, None);
        self.frame(source, Some(true));
        self.frame(target, None);
        self.frame(target, None);
    }

    fn accept_edits(&self) {
        for (param, value) in self.host.0.lock().unwrap().drain(..) {
            // All parameter pointers belong to the active panel's host controls.
            unsafe { param.set_normalized_value(value) };
        }
    }
}

#[test]
fn dragging_an_envelope_glows_and_adds_one_existing_engine_route() {
    let mut h = Harness::new();
    let engine = Engine::Learning;
    let output_parameter = specs(engine as usize)
        .iter()
        .enumerate()
        .find(|(parameter, _)| engine_target_is_db_output(engine, *parameter))
        .unwrap()
        .0;
    let target = Destination::Engine(engine_target(0, engine, output_parameter).unwrap());
    let knob = destination_position(&h.ctx, target).expect("visible engine output knob");
    h.drag_to(1, knob);
    assert!(h.host.0.lock().unwrap().is_empty());
    assert!(h.output.shapes.iter().any(|shape| match &shape.shape {
        Shape::Circle(circle) => circle.center.distance(knob) < 1. && circle.stroke.width >= 2.,
        _ => false,
    }));
    h.frame(knob, Some(false));
    let writes = h.host.0.lock().unwrap().len();
    assert!(writes > 0);

    // Host automation notification can complete after a second UI gesture.
    h.drag_to(1, knob);
    h.frame(knob, Some(false));
    assert_eq!(h.host.0.lock().unwrap().len(), writes);
    h.accept_edits();
    let route = &h.panel.controls.routes[0];
    assert_eq!(route.source.value(), 1);
    assert_eq!(Destination::from_route(route), target);
    assert_eq!(route.amount.value(), 1.0);
    assert!(h.panel.controls.routes[1].is_empty());
    h.frame(Pos2::ZERO, None);

    h.click(h.label("Clear"));
    h.accept_edits();
    assert!(h.panel.controls.routes[0].is_empty());
}

#[test]
fn filters_accept_lfo_drops_and_blank_space_preserves_partial_routes() {
    let mut h = Harness::new();
    let amount = &h.panel.controls.routes[0].amount;
    unsafe {
        amount
            .as_ptr()
            .set_normalized_value(amount.preview_normalized(0.5))
    };

    h.click(h.label("Filters"));
    let blank = egui::pos2(723., 327.);
    h.drag_to(5, blank);
    h.frame(blank, Some(false));
    assert!(h.host.0.lock().unwrap().is_empty());

    let cutoff = Destination::Rack(FILTER_TARGET_START);
    let knob = destination_position(&h.ctx, cutoff).expect("visible filter cutoff knob");
    h.drag_to(5, knob);
    h.frame(knob, Some(false));
    h.accept_edits();
    assert_eq!(h.panel.controls.routes[0].source.value(), 0);
    assert_eq!(h.panel.controls.routes[0].amount.value(), 0.5);
    let route = &h.panel.controls.routes[1];
    assert_eq!(route.source.value(), 5);
    assert_eq!(Destination::from_route(route), cutoff);
    assert_eq!(route.amount.value(), 1.0);
}

#[test]
fn master_envelope_drop_starts_at_full_depth_and_does_not_rewrite_existing_routes() {
    let mut h = Harness::new();
    let target = Destination::Rack(MASTER_TARGET);
    let master = destination_position(&h.ctx, target).expect("visible master slider");
    h.drag_to(1, master);
    h.frame(master, Some(false));
    h.accept_edits();
    let route = &h.panel.controls.routes[0];
    assert_eq!(route.source.value(), 1);
    assert_eq!(Destination::from_route(route), target);
    assert_eq!(route.amount.value(), 1.0);

    // The depth chosen by an existing project stays intact on a repeated drop.
    unsafe {
        route
            .amount
            .as_ptr()
            .set_normalized_value(route.amount.preview_normalized(0.37))
    };
    h.frame(Pos2::ZERO, None);
    h.drag_to(1, master);
    h.frame(master, Some(false));
    h.accept_edits();
    assert!((h.panel.controls.routes[0].amount.value() - 0.37).abs() < 1e-6);
    assert!(h.panel.controls.routes[1].is_empty());
}

#[test]
fn external_module_drop_uses_shared_rack_route_without_local_parameter_edits() {
    let mut h = Harness::new();
    mirror_rack_modulation::ui::set_module(&h.ctx, Some(0));
    let destination = Destination::Rack(MASTER_TARGET);
    let target = destination_position(&h.ctx, destination).unwrap();
    h.drag_to(1, target);
    // The next panel belongs to a different In The Box slot. Keep the Egui
    // context and pointer state but replace the owning Hyacinth controls.
    h.panel =
        EmbeddedHyacinthUltraPanel::new(Arc::default(), std::array::from_fn(|_| Arc::default()));
    mirror_rack_modulation::ui::set_module(&h.ctx, Some(1));
    h.frame(target, None);
    h.frame(target, Some(false));
    let requests = mirror_rack_modulation::ui::finish_frame(&h.ctx);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].source_slot, 0);
    assert_eq!(requests[0].source, 0, "Env 1 is common source zero");
    assert_eq!(requests[0].target_slot, 1);
    assert_eq!(requests[0].target, MASTER_TARGET as u32);
    assert!(h.host.0.lock().unwrap().is_empty());
}

#[test]
fn engine_factory_loads_invalidate_cross_module_cables_only_after_selection() {
    let mut h = Harness::new();
    mirror_rack_modulation::ui::set_module(&h.ctx, Some(2));
    h.click(h.label("Preset · Newborn — pure sine"));
    assert!(mirror_rack_modulation::ui::take_replacements(&h.ctx).is_empty());
    h.click(h.label("Newborn — pure sine"));
    assert_eq!(
        mirror_rack_modulation::ui::take_replacements(&h.ctx),
        vec![2]
    );

    let engine = &h.panel.controls.engine(0).engine;
    unsafe {
        engine
            .as_ptr()
            .set_normalized_value(engine.preview_normalized(Engine::Percolation as i32));
    }
    h.frame(Pos2::ZERO, None);
    h.frame(Pos2::ZERO, None);
    h.click(h.label("Factory starting setups"));
    assert!(mirror_rack_modulation::ui::take_replacements(&h.ctx).is_empty());
    h.click(h.label("Fresh forest / 128 Hz"));
    assert_eq!(
        mirror_rack_modulation::ui::take_replacements(&h.ctx),
        vec![2]
    );
}

#[test]
fn macro_and_seq_pages_route_their_handles_into_existing_engine_knobs(){
 let mut h=Harness::new();let target=Destination::Engine(engine_target(0,Engine::Learning,3).unwrap());
 let knob=destination_position(&h.ctx,target).expect("engine knob");h.click(h.label("Macros"));
 h.drag_to(9,knob);h.frame(knob,Some(false));h.accept_edits();assert_eq!(h.panel.controls.routes[0].source_index(),9);
 assert_eq!(h.panel.controls.routes[0].amount.value(),1.0);
 h.click(h.label("Seq"));h.drag_to(13,knob);h.frame(knob,Some(false));h.accept_edits();
 assert_eq!(h.panel.controls.routes[1].source_index(),13);assert_eq!(h.panel.controls.routes[0].source_index(),9);
}
