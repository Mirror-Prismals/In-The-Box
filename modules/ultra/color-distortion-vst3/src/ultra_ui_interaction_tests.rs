//! Real pointer events through the complete editor, including overlapping layers.
use super::*;
use crate::editor::{draw_ultra, UltraUiState};
use crate::ultra::UltraDisplay;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Host(Mutex<Vec<(u8, ParamPtr, f32)>>, Mutex<Option<PluginState>>);
impl GuiContext for Host {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }
    fn request_resize(&self) -> bool {
        true
    }
    unsafe fn raw_begin_set_parameter(&self, p: ParamPtr) {
        self.0.lock().unwrap().push((0, p, 0.));
    }
    unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, v: f32) {
        self.0.lock().unwrap().push((1, p, v));
    }
    unsafe fn raw_end_set_parameter(&self, p: ParamPtr) {
        self.0.lock().unwrap().push((2, p, 0.));
    }
    fn get_state(&self) -> PluginState {
        PluginState {
            version: "test".into(),
            params: Default::default(),
            fields: Default::default(),
        }
    }
    fn set_state(&self, state: PluginState) {
        *self.1.lock().unwrap() = Some(state);
    }
}
struct Harness {
    ctx: egui::Context,
    state: UltraUiState,
    c: UltraControls,
    d: UltraDisplay,
    host: Arc<Host>,
    tick: u32,
    shapes: Vec<egui::epaint::ClippedShape>,
}
impl Harness {
    fn new() -> Self {
        let mut h = Self {
            ctx: Default::default(),
            state: Default::default(),
            c: Default::default(),
            d: Default::default(),
            host: Default::default(),
            tick: 0,
            shapes: vec![],
        };
        h.state.gui = Some(h.host.clone());
        h.frame(Pos2::ZERO, None);
        h.frame(Pos2::ZERO, None);
        h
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
        let setter = ParamSetter::new(self.host.as_ref());
        let out = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 980.))),
                time: Some(self.tick as f64 / 60.),
                max_texture_side: Some(8192),
                events,
                ..Default::default()
            },
            |ctx| draw_ultra(ctx, &mut self.state, &self.c, &self.d, Some(&setter)),
        );
        self.tick += 1;
        self.shapes = out.shapes;
    }
    fn click(&mut self, pos: Pos2) {
        for down in [None, Some(true), Some(false), None] {
            self.frame(pos, down);
        }
    }
    fn drag_source(&mut self, source: usize, destination: Pos2) {
        let handle = self
            .ctx
            .data(|data| data.get_temp::<Pos2>(egui::Id::new(("mod-drag-test-source", source))))
            .expect("visible modulation source handle");
        self.frame(handle, None);
        self.frame(handle, Some(true));
        self.frame(destination, None);
        self.frame(destination, None);
        assert!(
            self.changes().is_empty(),
            "dragging must not edit a parameter"
        );
        self.frame(destination, Some(false));
    }
    fn label(&self, label: &str, accept: impl Fn(Pos2) -> bool) -> Pos2 {
        self.shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape {
                    let center = t.pos + t.galley.size() * 0.5;
                    (t.galley.text() == label && accept(center)).then_some(center)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| {
                panic!(
                    "Missing label {label}: {:?}",
                    self.shapes
                        .iter()
                        .filter_map(|s| if let egui::Shape::Text(t) = &s.shape {
                            Some((t.galley.text(), t.pos))
                        } else {
                            None
                        })
                        .collect::<Vec<_>>()
                )
            })
    }
    fn knob_tip(&self, center: Pos2) -> Pos2 {
        self.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, .. }
                    if (points[0].distance(center) - 21.).abs() < 0.01
                        && (points[1].distance(center) - 31.).abs() < 0.01 =>
                {
                    Some(points[1])
                }
                _ => None,
            })
            .expect("knob pointer")
    }
    fn changes(&self) -> Vec<(ParamPtr, f32)> {
        self.host
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|&(kind, p, v)| (kind == 1).then_some((p, v)))
            .collect()
    }
    fn clear(&self) {
        self.host.0.lock().unwrap().clear();
    }

    fn accept_edits(&self) {
        for (param, value) in self.changes() {
            // The harness owns these parameters for the entire host gesture.
            unsafe { param.set_normalized_value(value) };
        }
    }
}

#[test]
fn pitch_bend_tab_edits_and_routes_to_each_oscillators_existing_controls() {
    let mut h = Harness::new();
    let tab = h.label("PITCH BEND", |p| (750.0..790.0).contains(&p.y));
    h.click(tab);

    for bank in 0..3 {
        let x = 60. + bank as f32 * 448.;
        let engine = &h.c.oscillators[bank].engine;
        for (label, param, index) in [
            ("BEND", engine.bend_range.as_ptr(), 0),
            ("MPE BEND", engine.mpe_bend_range.as_ptr(), 1),
        ] {
            let title = h.label(label, |p| (x..x + 405.).contains(&p.x) && p.y > 795.);
            let track = Pos2::new(x + 153., title.y);
            h.clear();
            h.click(track);
            let changes = h.changes();
            assert!(!changes.is_empty(), "{label} did not respond for bank {bank}");
            assert!(changes.iter().all(|&(id, _)| id == param));

            h.clear();
            h.drag_source(1, track);
            let offset = bank * 2 + index;
            let route = &h.c.routes[offset];
            let (_, extended) = ModRoute::target_values(BEND_RANGE_TARGET_START + offset);
            assert!(h.changes().contains(&(
                route.extended_target.as_ptr(),
                route.extended_target.preview_normalized(extended),
            )));
            h.accept_edits();
        }
    }
}

#[test]
fn head_arrow_adds_a_local_color_route_without_changing_legacy_source_ids() {
    let mut h = Harness::new();
    h.drag_source(crate::ultra_params::HEAD_SOURCE_START, egui::pos2(203., 373.));
    h.accept_edits();
    let route = &h.c.routes[0];
    assert_eq!(route.source.value(), 0);
    assert_eq!(route.extended_source.value(), 1);
    assert_eq!(route.source_index(), 11);
    assert_eq!(route.target_index(), 7);
}

#[test]
fn dragging_an_envelope_to_the_engine_output_adds_a_matrix_route() {
    let mut h = Harness::new();
    h.drag_source(1, egui::pos2(203., 373.));

    let route = &h.c.routes[0];
    let changes = h.changes();
    assert!(changes.contains(&(route.source.as_ptr(), route.source.preview_normalized(1))));
    assert!(changes.contains(&(route.target.as_ptr(), route.target.preview_normalized(7))));
    assert!(changes.contains(&(route.amount.as_ptr(), route.amount.preview_normalized(1.0))));
    assert!(changes.iter().all(|(param, _)| [
        route.source.as_ptr(),
        route.target.as_ptr(),
        route.extended_target.as_ptr(),
        route.amount.as_ptr(),
    ]
    .contains(param)));

    // Accept the same changes a host would, then open the normal route table.
    h.accept_edits();
    let modulation = h.label("MODULATION", |p| p.y > 740.);
    h.click(modulation);
    h.label("Envelope 1", |p| p.y > 790.);
    h.label("A Output", |p| p.y > 790.);
    h.label("+100%", |p| p.y > 790.);

    let clear = h.label("Clear", |p| p.y > 790.);
    h.clear();
    h.click(clear);
    let route = &h.c.routes[0];
    assert!(h.changes().contains(&(route.source.as_ptr(), 0.)));
    assert!(h.changes().contains(&(route.target.as_ptr(), 0.)));
    assert!(h
        .changes()
        .contains(&(route.amount.as_ptr(), route.amount.preview_normalized(1.))));
}

#[test]
fn lfo_drag_uses_the_extended_destination_and_ignores_a_blank_drop() {
    let mut h = Harness::new();
    let lfos = h.label("LFOS", |p| p.y < 190.);
    h.click(lfos);
    h.drag_source(6, egui::pos2(1410., 710.));
    assert!(h.changes().is_empty());

    h.drag_source(6, egui::pos2(1118., 330.));
    let route = &h.c.routes[0];
    let (_, extended) = ModRoute::target_values(LFO_TARGET_START);
    assert!(h.changes().contains(&(
        route.extended_target.as_ptr(),
        route.extended_target.preview_normalized(extended),
    )));
    assert!(h
        .changes()
        .contains(&(route.source.as_ptr(), route.source.preview_normalized(6))));
}

#[test]
fn ultra_browser_loads_a_full_mono_patch_without_automation_gestures() {
    use nih_plug::wrapper::state::ParamValue;
    let mut h = Harness::new();
    let open = h.label("PRESETS   /   Current patch", |_| true);
    h.click(open);
    let bass = h.label("Bass", |_| true);
    h.click(bass);
    let patch = h.label("Copper Coil", |_| true);
    h.click(patch);
    let load = h.label("Load patch", |_| true);
    h.click(load);
    let snapshot = h.host.1.lock().unwrap();
    let state = snapshot
        .as_ref()
        .expect("loading a patch must use the host state path");
    assert_eq!(state.params.len(), h.c.param_map().len());
    assert!(matches!(
        state.params["engine_voice_limit_1"],
        ParamValue::I32(1)
    ));
    for bank in 1..=3 {
        assert!(matches!(
            state.params[&format!("engine_glissando_ms_{bank}")],
            ParamValue::F32(0.0)
        ));
        assert!(matches!(
            state.params[&format!("engine_lab_clip_enabled_{bank}")],
            ParamValue::Bool(false)
        ));
        for (axis, default) in ["l", "a", "b"]
            .into_iter()
            .zip(crate::LAB_CLIP_DEFAULT_OFFSETS)
        {
            assert!(matches!(
                state.params[&format!("engine_lab_clip_{axis}_{bank}")],
                ParamValue::F32(value) if value == default
            ));
        }
    }
    assert!(matches!(state.params["mod_source_1"], ParamValue::I32(1)));
    assert!(matches!(state.params["mod_target_1"], ParamValue::I32(25)));
    for bank in 1..=2 {
        assert!(matches!(
            state.params[&format!("filter_comb_{bank}")],
            ParamValue::Bool(false)
        ));
    }
    assert_eq!(state.fields["ultra_preset_name"], "\"Copper Coil\"");
    assert!(
        h.changes().is_empty(),
        "loading should be one state change, not a series of gestures"
    );
}
#[test]
fn ultra_presets_remain_clickable_after_editing_sidebar() {
    let mut h = Harness::new();
    let presets = h.label("PRESETS   /   Current patch", |_| true);
    h.click(presets);
    let close = h.label("Close", |_| true);
    h.click(close);

    let env = h.label("ENV 2", |_| true);
    h.click(env);
    let attack = Pos2::new(1118., 321.);
    let dragged = attack - Vec2::new(0., 26.);
    h.frame(attack, None);
    h.frame(attack, Some(true));
    h.frame(dragged, None);
    h.frame(dragged, Some(false));
    assert!(h
        .changes()
        .iter()
        .any(|&(param, _)| param == h.c.envelopes[1].attack.as_ptr()));

    h.click(presets);
    let close = h.label("Close", |_| true);
    h.click(close);
    let oscillator = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(oscillator);
    assert_eq!(h.state.selected, 1);
    h.click(presets);
    h.label("Close", |_| true);
}

#[test]
fn ultra_engine_selection_preserves_stock_control_hitboxes() {
    let mut h = Harness::new();
    let b = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(b);
    assert_eq!(
        h.state.selected, 1,
        "right bank selector should be clickable"
    );
    h.clear();
    h.label("COLOR: RGB", |p| p.x < 1000.);
    h.click(egui::pos2(329., 373.));
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[1].engine.icosik.as_ptr(), 1.)],
        "extension must not intercept the original panel, and B must edit B only"
    );
    let a = h.label("OSCILLATOR A", |p| p.x > 1000. && p.y < 740.);
    h.click(a);
    assert_eq!(h.state.selected, 0);
}

#[test]
fn filter_comb_is_a_unified_mode_and_edits_only_the_selected_filter() {
    let mut h = Harness::new();
    let filters = h.label("FILTERS", |p| p.x > 1000. && p.y < 185.);
    h.click(filters);
    let b = h.label("FILTER B", |p| p.x > 1000. && p.y < 230.);
    h.click(b);
    let mode = h.label("Low-pass", |p| p.x > 1000. && p.y < 478.);
    h.click(mode);
    let comb = h.label("Comb", |p| p.x > 1000.);
    h.clear();
    h.click(comb);
    assert_eq!(h.changes(), vec![(h.c.filters[1].comb.as_ptr(), 1.0)]);

    // Simulate the host accepting the recorded Comb edit before choosing a
    // different mode. No classic slot was modified by entering Comb.
    h.c.filters[1].comb = BoolParam::new("Comb", true);
    h.frame(Pos2::ZERO, None);
    h.frame(Pos2::ZERO, None);
    let mode = h.label("Comb", |p| p.x > 1000. && p.y < 478.);
    h.click(mode);
    let band = h.label("Band-pass", |p| p.x > 1000.);
    h.clear();
    h.click(band);
    let b = &h.c.filters[1];
    assert_eq!(
        h.changes(),
        vec![
            (b.kind.as_ptr(), b.kind.preview_normalized(2)),
            (b.comb.as_ptr(), 0.0)
        ]
    );
}

#[test]
fn lab_clip_tab_edits_only_the_selected_oscillator() {
    let mut h = Harness::new();
    let b = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(b);
    let tab = h.label("LAB CLIP", |p| p.x > 1000. && p.y < 195.);
    h.click(tab);
    assert_eq!(h.state.selected, 1);
    h.clear();

    let enable = h.label("ENABLED", |p| p.x > 1000. && p.y < 235.);
    h.click(enable);
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[1].engine.lab_clip_enabled.as_ptr(), 1.0)]
    );

    let engine = &h.c.oscillators[1].engine;
    let offsets = [
        (engine.lab_clip_l.as_ptr(), "L* OFFSET", 1084.),
        (engine.lab_clip_a.as_ptr(), "a* OFFSET", 1218.),
        (engine.lab_clip_b.as_ptr(), "b* OFFSET", 1352.),
    ];
    for (param, label, x) in offsets {
        h.label(label, |p| p.x > x - 40. && p.x < x + 40.);
        h.clear();
        let start = Pos2::new(x, 321.);
        let end = start - Vec2::new(0., 24.);
        h.frame(start, None);
        h.frame(start, Some(true));
        h.frame(end, None);
        h.frame(end, Some(false));
        let changes = h.changes();
        assert!(!changes.is_empty(), "{label} must be draggable");
        assert!(changes.iter().all(|&(target, _)| target == param));
    }

    let a = h.label("OSCILLATOR A", |p| p.x > 1000. && p.y < 740.);
    h.click(a);
    assert_eq!(h.state.selected, 0);
    h.clear();
    h.click(enable);
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[0].engine.lab_clip_enabled.as_ptr(), 1.0)]
    );
}

#[test]
fn glissando_is_editable_only_for_the_midi_oscillator() {
    let mut h = Harness::new();
    for (bank, oscillator) in h.c.oscillators.iter_mut().enumerate() {
        oscillator.trigger = IntParam::new(
            "Trigger mode",
            bank as i32,
            IntRange::Linear { min: 0, max: 2 },
        );
    }
    h.frame(Pos2::ZERO, None);
    h.frame(Pos2::ZERO, None);
    for bank in 0..3 {
        let x = 60. + bank as f32 * 448.;
        let control = h.label("Off", |p| p.x > x && p.x < x + 405. && p.y > 880.);
        h.clear();
        h.frame(control, None);
        h.frame(control, Some(true));
        for delta in [24., 41.] {
            h.frame(control + Vec2::new(delta, 0.), None);
        }
        h.frame(control + Vec2::new(41., 0.), Some(false));
        let edits = h.host.0.lock().unwrap();
        if bank == 1 {
            let parameter = h.c.oscillators[bank].engine.glissando_ms.as_ptr();
            assert_eq!(edits.first().map(|edit| edit.0), Some(0));
            assert_eq!(edits.last().map(|edit| edit.0), Some(2));
            assert!(edits.iter().all(|edit| edit.1 == parameter));
            assert!(edits
                .iter()
                .any(|&(kind, _, value)| kind == 1 && value > 0.0));
        } else {
            assert!(
                edits.is_empty(),
                "Free and Lock must disable glissando edits"
            );
        }
    }
}

#[test]
fn ultra_color_order_button_cycles_only_the_selected_oscillator() {
    let mut h = Harness::new();
    let b = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(b);
    assert_eq!(h.state.selected, 1);
    for (index, label) in ifs_dsp::ColorOrder::LABELS.iter().enumerate() {
        Arc::get_mut(&mut h.c.oscillators[1].engine)
            .unwrap()
            .color_order =
            IntParam::new("Order", index as i32, IntRange::Linear { min: 0, max: 5 });
        h.frame(Pos2::ZERO, None);
        h.clear();
        h.label(label, |p| p.distance(egui::pos2(915., 252.)) < 1.);
        h.click(egui::pos2(915., 190.));
        let param = &h.c.oscillators[1].engine.color_order;
        assert_eq!(
            h.changes(),
            vec![(
                param.as_ptr(),
                param.preview_normalized(((index + 1) % 6) as i32)
            )]
        );
    }
}

#[test]
fn ultra_anna_button_edits_the_selected_oscillator() {
    let mut h = Harness::new();
    let oscillator_b = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(oscillator_b);
    assert_eq!(h.state.selected, 1);
    h.label("8D", |p| p.distance(egui::pos2(77., 583.)) < 1.);
    h.label("OFF", |p| p.distance(egui::pos2(77., 645.)) < 1.);
    h.click(egui::pos2(77., 645.));
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[1].engine.anna.as_ptr(), 1.)]
    );
}

#[test]
fn ultra_moth_cycles_all_modes_for_the_selected_oscillator() {
    let mut h = Harness::new();
    let oscillator_b = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(oscillator_b);
    assert_eq!(h.state.selected, 1);
    for (mode, label) in crate::MOTH_MODES.iter().enumerate() {
        Arc::get_mut(&mut h.c.oscillators[1].engine)
            .unwrap()
            .moth_mode = IntParam::new(
            "Moth Dance",
            mode as i32,
            IntRange::Linear { min: 0, max: 2 },
        );
        h.frame(Pos2::ZERO, None);
        h.clear();
        h.label(label, |p| p.distance(egui::pos2(785., 252.)) < 1.);
        h.click(egui::pos2(785., 190.));
        let param = &h.c.oscillators[1].engine.moth_mode;
        assert_eq!(
            h.changes(),
            vec![(
                param.as_ptr(),
                param.preview_normalized(((mode + 1) % 3) as i32)
            )]
        );
    }
}

#[test]
fn ultra_su3_switch_selects_blend_knob_and_edits_the_existing_engine() {
    let mut h = Harness::new();
    let switch = egui::pos2(450., 105.);
    let dial = egui::pos2(329., 509.);
    h.label("OFF", |p| p.distance(dial) < 1.);

    h.click(switch);
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[0].engine.transform_knobs.as_ptr(), 1.)]
    );
    h.accept_edits();
    h.clear();
    h.frame(dial, None);
    h.label("0.0 %", |p| p.distance(dial + Vec2::new(0., 62.)) < 1.);

    h.frame(dial, Some(true));
    let drag = dial - Vec2::new(0., 60.);
    h.frame(drag, None);
    h.frame(drag, Some(false));
    let blend = h.c.oscillators[0].engine.engine_blend.as_ptr();
    let mode = h.c.oscillators[0].engine.mode.as_ptr();
    assert!(h
        .changes()
        .iter()
        .any(|&(param, value)| { param == blend && value > 0. && value < 1. }));
    assert!(h.changes().contains(&(mode, 1.)));
    h.accept_edits();
    h.clear();

    h.click(switch);
    h.accept_edits();
    h.clear();
    h.frame(dial, None);
    h.label("MIX", |p| p.distance(dial) < 1.);
    h.click(dial);
    assert_eq!(h.changes(), vec![(mode, 0.)]);
}

#[test]
fn rack_connection_moves_feedback_pointer_and_disconnect_restores_base() {
    use mirror_rack_modulation::ui::{set_display_routes, set_module};
    let mut h = Harness::new();
    let dial = egui::pos2(203., 237.);
    set_module(&h.ctx, Some(1));
    h.frame(Pos2::ZERO, None);
    let initial = h.knob_tip(dial);
    let base = h.c.oscillators[0].engine.feedback.value();
    let offset = if base < 0.5 { 0.5 } else { -0.5 };
    set_display_routes(&h.ctx, vec![(1, 2, offset)]);
    h.frame(Pos2::ZERO, None);
    assert!(initial.distance(h.knob_tip(dial)) > 10.);
    set_display_routes(&h.ctx, vec![]);
    h.frame(Pos2::ZERO, None);
    assert_eq!(h.knob_tip(dial), initial);
    assert!(h.changes().is_empty());
}

#[test]
fn ultra_output_displays_live_level_and_edits_the_saved_base() {
    let mut h = Harness::new();
    let live = &h.d.engines[0].effective_output;
    live.store(0.21_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    h.frame(Pos2::ZERO, None);
    h.label("21.0 %", |p| {
        (p.x - 203.0).abs() < 1.0 && (p.y - 435.0).abs() < 2.0
    });
    h.d.engines[0]
        .effective_output
        .store(0.0_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    h.frame(Pos2::ZERO, None);
    h.label("0.0 %", |p| {
        (p.x - 203.0).abs() < 1.0 && (p.y - 435.0).abs() < 2.0
    });
    assert!(h.changes().is_empty());

    h.d.engines[0]
        .effective_output
        .store(0.21_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    let start = Pos2::new(203.0, 373.0);
    let finish = Pos2::new(203.0, 349.0);
    h.frame(start, None);
    h.frame(start, Some(true));
    h.frame(finish, None);
    h.frame(finish, Some(false));
    let gain = &h.c.oscillators[0].engine.gain;
    let edits = h.changes();
    assert!(!edits.is_empty());
    assert!(edits.iter().all(|&(id, value)| {
        id == gain.as_ptr() && value <= gain.unmodulated_normalized_value() + 0.101
    }));
}
#[test]
fn ultra_filter_knobs_show_each_banks_modulation_and_drag_from_base() {
    let mut h = Harness::new();
    let filters = h.label("FILTERS", |p| p.y < 200.);
    h.click(filters);
    let cutoff = egui::pos2(1118., 330.);
    let resonance = egui::pos2(1318., 330.);
    let base_pointers = [h.knob_tip(cutoff), h.knob_tip(resonance)];
    for (slot, value) in
        h.d.filter_values
            .iter()
            .zip([300.0_f32, 0.75, 2700.0, 0.25])
    {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
    h.frame(Pos2::ZERO, None);
    h.label("300.0 Hz", |p| {
        p.distance(cutoff + Vec2::new(0., 70.)) < 2.0
    });
    h.label("0.75", |p| p.distance(resonance + Vec2::new(0., 70.)) < 2.0);
    let a_pointers = [h.knob_tip(cutoff), h.knob_tip(resonance)];
    assert!(a_pointers
        .iter()
        .zip(base_pointers)
        .all(|(a, base)| a.distance(base) > 10.0));

    let bank_b = h.label("FILTER B", |p| p.x > 1000. && p.y < 240.);
    h.click(bank_b);
    h.label("2700.0 Hz", |p| {
        p.distance(cutoff + Vec2::new(0., 70.)) < 2.0
    });
    h.label("0.25", |p| p.distance(resonance + Vec2::new(0., 70.)) < 2.0);
    assert!(h.knob_tip(cutoff).distance(a_pointers[0]) > 1.0);
    assert!(h.knob_tip(resonance).distance(a_pointers[1]) > 1.0);
    assert!(h.changes().is_empty());

    let end = cutoff - Vec2::new(0.0, 24.0);
    h.frame(cutoff, None);
    h.frame(cutoff, Some(true));
    h.frame(end, None);
    h.frame(end, Some(false));
    let parameter = &h.c.filters[1].cutoff;
    let expected = (parameter.unmodulated_normalized_value() + 0.1).min(1.0);
    let edits = h.changes();
    assert!(!edits.is_empty());
    assert!(edits
        .iter()
        .all(|&(p, v)| p == parameter.as_ptr() && (v - expected).abs() < 0.001));
}

#[test]
fn ultra_cross_mod_knob_tracks_live_depth_and_edits_the_saved_base() {
    let mut h = Harness::new();
    let tab = h.label("CROSS-MODULATION", |p| p.y > 740.);
    h.click(tab);
    let center = egui::pos2(158., 858.);
    assert!((h.knob_tip(center).x - center.x).abs() < 0.01);

    for value in [2400.0_f32, -1200.0, 0.0] {
        h.d.fm_depths[0].store(value.to_bits(), Ordering::Relaxed);
        h.frame(Pos2::ZERO, None);
        h.label(&format!("{value:.1} Hz"), |p| {
            p.distance(egui::pos2(158., 928.)) < 1.0
        });
        assert!(
            ((h.knob_tip(center).x - center.x) / 31.0
                - (270.0 * value / 8000.0).to_radians().sin())
            .abs()
                < 0.001
        );
    }
    assert!(h.changes().is_empty());

    h.d.fm_depths[0].store(2400.0_f32.to_bits(), Ordering::Relaxed);
    let end = center - Vec2::new(0.0, 24.0);
    h.frame(center, None);
    h.frame(center, Some(true));
    h.frame(end, None);
    h.frame(end, Some(false));
    let edits = h.changes();
    let depth = &h.c.fm[0].depth;
    assert!(edits
        .iter()
        .any(|&(p, v)| p == depth.as_ptr() && (v - 0.6).abs() < 0.001));
    assert!(edits
        .iter()
        .all(|&(p, v)| p == depth.as_ptr() && (0.5..=0.601).contains(&v)));
}

#[test]
fn ultra_ring_depth_bypass_and_source_are_independent_controls() {
    let mut h = Harness::new();
    let tab = h.label("RING MOD", |p| p.y > 740.);
    h.click(tab);
    h.clear();
    h.frame(egui::pos2(650., 858.), Some(true));
    h.frame(egui::pos2(650., 834.), None);
    h.frame(egui::pos2(650., 834.), Some(false));
    let changes = h.changes();
    assert!(!changes.is_empty(), "ring B depth must react to drag");
    assert!(
        changes
            .iter()
            .all(|&(p, v)| p == h.c.oscillators[1].ring_amount.as_ptr() && v > 0.),
        "ring B depth must not edit A or C: {changes:?}"
    );
    h.clear();
    let bypass = h.label("BYPASS", |p| p.x > 750. && p.x < 1000. && p.y > 740.);
    h.click(bypass);
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[1].ring_bypass.as_ptr(), 1.)]
    );
    h.clear();
    let source = h.label("Oscillator A", |p| p.x > 750. && p.x < 1000. && p.y > 740.);
    h.click(source);
    let alternate = h.label("Oscillator C", |p| p.x > 750. && p.x < 1000. && p.y > 740.);
    h.click(alternate);
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[1].ring_source.as_ptr(), 1.)],
        "normalized1 selects C for B"
    );
}
#[test]
fn ultra_routing_edits_voice_limit_for_an_individual_lane() {
    let mut h = Harness::new();
    h.c.oscillators[0].trigger = IntParam::new("Trigger", 0, IntRange::Linear { min: 0, max: 2 });
    h.c.oscillators[1].trigger = IntParam::new("Trigger", 2, IntRange::Linear { min: 0, max: 2 });
    h.frame(Pos2::ZERO, None);
    let free = h.label("Free running", |p| p.x < 450. && p.y > 740.);
    h.click(free);
    assert!(h.changes().is_empty());

    let poly = h.label("16 voices", |p| p.x > 500. && p.x < 850. && p.y > 740.);
    h.click(poly);
    let mono = h.label("1 (Mono)", |p| p.x > 500. && p.x < 850.);
    h.click(mono);
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[1].engine.voice_limit.as_ptr(), 0.)]
    );
}
#[test]
fn ultra_firmware_workspace_has_no_extra_control_overlay() {
    let mut h = Harness::new();
    let button = h.label("Remove faceplate", |p| p.x < 1000.);
    h.click(button);
    assert!(h.state.states[0].firmware_ui.open);
    let overlay = h
        .shapes
        .iter()
        .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="OSCILLATOR B"));
    assert!(
        !overlay,
        "Ultra side controls must not cover the open firmware workspace"
    );
}

#[test]
fn thermal_has_a_separate_type_and_all_nine_controls_are_accessible(){
 let mut h=Harness::new();let filters=h.label("FILTERS",|p|p.x>1000.&&p.y<185.);h.click(filters);let b=h.label("FILTER B",|p|p.x>1000.&&p.y<230.);h.click(b);let mode=h.label("Low-pass",|p|p.x>1000.&&p.y<478.);h.click(mode);let thermal=h.label("Thermal",|p|p.x>1000.);h.clear();h.click(thermal);assert_eq!(h.changes(),vec![(h.c.filters[1].thermal_mode.as_ptr(),1.)]);
 h.c.filters[1].thermal_mode=BoolParam::new("Thermal",true);h.frame(Pos2::ZERO,None);h.frame(Pos2::ZERO,None);let button=h.label("Thermal controls…",|_|true);h.click(button);for label in thermal_dsp::LABELS{h.label(label,|_|true);}h.label("Reset motion",|_|true);
}

#[test]
fn gravity_is_separate_and_all_eight_controls_and_release_work(){
 let mut h=Harness::new();let filters=h.label("FILTERS",|p|p.x>1000.&&p.y<185.);h.click(filters);let b=h.label("FILTER B",|p|p.x>1000.&&p.y<230.);h.click(b);let mode=h.label("Low-pass",|p|p.x>1000.&&p.y<478.);h.click(mode);let gravity=h.label("Gravity",|p|p.x>1000.);h.clear();h.click(gravity);assert_eq!(h.changes(),vec![(h.c.filters[1].gravity_mode.as_ptr(),1.)]);
 h.c.filters[1].gravity_mode=BoolParam::new("Gravity",true);h.frame(Pos2::ZERO,None);h.frame(Pos2::ZERO,None);let button=h.label("Gravity controls…",|_|true);h.click(button);for label in gravity_dsp::LABELS{h.label(label,|_|true);}let release=h.label("Zero gravity / release field",|_|true);h.clear();h.click(release);assert_eq!(h.changes(),vec![(h.c.filters[1].gravity.gravity.as_ptr(),h.c.filters[1].gravity.gravity.preview_normalized(0.))]);
}

#[test]
fn temporal_has_nine_controls_and_neutralize_changes_only_the_field(){
 let mut h=Harness::new();let filters=h.label("FILTERS",|p|p.x>1000.&&p.y<185.);h.click(filters);let b=h.label("FILTER B",|p|p.x>1000.&&p.y<230.);h.click(b);let mode=h.label("Low-pass",|p|p.x>1000.&&p.y<478.);h.click(mode);let temporal=h.label("Temporal",|p|p.x>1000.);h.clear();h.click(temporal);assert_eq!(h.changes(),vec![(h.c.filters[1].temporal_mode.as_ptr(),1.)]);
 h.c.filters[1].temporal_mode=BoolParam::new("Temporal",true);h.c.filters[1].surprise.meter.configure_schedule(48000.,[2560,2048,2048,2048]);h.frame(Pos2::ZERO,None);h.frame(Pos2::ZERO,None);let button=h.label("Temporal controls…",|_|true);h.click(button);for label in temporal_dsp::LABELS{h.label(label,|_|true);}h.label("Filter latency: 42.67 ms",|_|true);let neutralize=h.label("Neutralize / flatten time field",|_|true);h.clear();h.click(neutralize);assert_eq!(h.changes(),vec![(h.c.filters[1].temporal.dispersion.as_ptr(),h.c.filters[1].temporal.dispersion.preview_normalized(0.)),(h.c.filters[1].temporal.tide.as_ptr(),h.c.filters[1].temporal.tide.preview_normalized(0.))]);
}

#[test]
fn every_spectral_panel_exposes_window_choices_with_host_gestures() {
    for kind in 0..4 {
        let mut h=Harness::new();
        let filters=h.label("FILTERS",|p|p.x>1000.&&p.y<185.);h.click(filters);
        let b=h.label("FILTER B",|p|p.x>1000.&&p.y<230.);h.click(b);
        match kind {
            0=>h.c.filters[1].surprise_mode=BoolParam::new("Surprise",true),
            1=>h.c.filters[1].thermal_mode=BoolParam::new("Thermal",true),
            2=>h.c.filters[1].gravity_mode=BoolParam::new("Gravity",true),
            _=>h.c.filters[1].temporal_mode=BoolParam::new("Temporal",true),
        }
        h.frame(Pos2::ZERO,None);h.frame(Pos2::ZERO,None);
        let button=h.label(["Surprise controls…","Thermal controls…","Gravity controls…","Temporal controls…"][kind],|_|true);h.click(button);
        h.label("Analysis window",|_|true);
        let combo=h.label("2048 samples",|_|true);h.click(combo);
        h.label("1024 samples",|_|true);
        let small=h.label("512 samples",|_|true);h.clear();h.click(small);
        let p=match kind {0=>&h.c.filters[1].surprise.window,1=>&h.c.filters[1].thermal.window,2=>&h.c.filters[1].gravity.window,_=>&h.c.filters[1].temporal.window};
        assert_eq!(h.changes(),vec![(p.as_ptr(),p.preview_normalized(0))]);
        let events=h.host.0.lock().unwrap();assert_eq!(events.iter().map(|e|e.0).collect::<Vec<_>>(),vec![0,1,2]);
    }
}

#[test]
fn macro_and_seq_handles_create_independent_live_matrix_connections(){
 let mut h=Harness::new();let at=h.label("MACROS",|p|p.y<200.);h.click(at);
 h.drag_source(35,egui::pos2(203.,373.));h.accept_edits();h.clear();
 assert_eq!(h.c.routes[0].source_index(),35);assert_eq!(h.c.routes[0].amount.value(),1.0);
 let at=h.label("SEQ",|p|p.y<200.);h.click(at);h.drag_source(39,egui::pos2(203.,373.));h.accept_edits();
 assert_eq!(h.c.routes[1].source_index(),39);assert_eq!(h.c.routes[1].amount.value(),1.0);
 assert_eq!(h.c.routes[0].source_index(),35);
}

#[test]
fn original_engraving_and_tape_stay_clear_of_live_labels() {
    let h = Harness::new();
    // These are the two lines in the 1440×980 Blender master.
    let engraving = Rect::from_min_max(Pos2::new(578., 53.), Pos2::new(862., 76.));
    let tape = Rect::from_min_max(Pos2::new(644., 77.), Pos2::new(796., 123.));
    let mut checked = [false; 2];
    for shape in &h.shapes {
        if let egui::Shape::Text(text) = &shape.shape {
            let label = text.galley.text().trim();
            if label.is_empty() {
                continue;
            }
            // Only the drawn glyphs can cover the sticker. The line box includes blank leading.
            let visible = text.visual_bounding_rect().intersect(shape.clip_rect);
            if visible.is_positive() {
                checked[0] |= label == "LAB";
                checked[1] |= label == "MOTH";
            }
            assert!(!visible.intersects(engraving) && !visible.intersects(tape),
                    "{label} covers the name or tape at {visible:?}");
        }
    }
    assert!(checked.into_iter().all(|seen| seen), "missing knob labels beneath the sticker");
}
