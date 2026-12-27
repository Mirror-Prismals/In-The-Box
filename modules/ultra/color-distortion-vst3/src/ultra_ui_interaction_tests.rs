//! Real pointer events through the complete editor, including overlapping layers.
use super::*;
use crate::editor::{draw_ultra, UltraUiState};
use crate::ultra::UltraDisplay;
use crate::ultra_params::LFO_TARGET_START;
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
    fn range_arc(&self, center: Pos2) -> Option<Vec<Pos2>> {
        self.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Path(path)
                if path.stroke.color == egui::epaint::ColorMode::Solid(crate::mod_drag::RANGE_COLOR)
                    && path.points.iter().all(|p| p.distance(center) < 50.) =>
            {
                Some(path.points.clone())
            }
            _ => None,
        })
    }

    fn knob_tip(&self, center: Pos2) -> Pos2 {
        self.scaled_knob_tip(center, 1.)
    }
    fn scaled_knob_tip(&self, center: Pos2, scale: f32) -> Pos2 {
        self.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, .. }
                    if (points[0].distance(center) - 21. * scale).abs() < 0.01
                        && (points[1].distance(center) - 31. * scale).abs() < 0.01 =>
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
    let tab = h.label("BEND RANGE", |p| (750.0..790.0).contains(&p.y));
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
fn midi_pitch_feedback_shows_source_and_stable_range() {
    let mut h = Harness::new();
    let feedback = egui::pos2(203., 237.);
    h.drag_source(crate::ultra_params::MIDI_PITCH_START, feedback);
    h.accept_edits();
    h.clear();
    assert_eq!(h.c.routes[0].amount.value(), 0.25);

    let mut runtime = crate::ultra::Runtime::new(48000., &h.c);
    let settings = runtime.begin_span(&h.c, &h.d);
    for note in [0, 12, 24, 52] {
        runtime.handle(NoteEvent::NoteOn {
            timing: 0, voice_id: None, channel: 0, note, velocity: 1.,
        }, &h.c);
        runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
        runtime.publish(&h.c, &h.d);
        h.frame(Pos2::ZERO, None);
        let source = f32::from_bits(h.d.sources[crate::ultra_params::MIDI_PITCH_START - 1].load(Ordering::Relaxed));
        assert!((source - note as f32 / 127.).abs() < 1e-6);
        h.label("65.0 %", |p| p.distance(feedback + Vec2::new(0., 62.)) < 2.);
        assert!(h.range_arc(feedback).is_some());
    }
    assert_eq!(h.c.oscillators[0].engine.feedback.value(), 0.65);
    assert!(h.changes().is_empty());

    // An explicitly saved full-depth route still reaches the upper limit.
    unsafe { h.c.routes[0].amount.as_ptr().set_normalized_value(1.); }
    let settings = runtime.begin_span(&h.c, &h.d);
    runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
    runtime.publish(&h.c, &h.d);
    h.frame(Pos2::ZERO, None);
    assert_eq!(h.d.engines[0].live_feedback(), Some(1.));
    h.label("65.0 %", |p| p.distance(feedback + Vec2::new(0., 62.)) < 2.);
}

#[test]
fn midi_pitch_handle_routes_the_selected_oscillator_to_feedback() {
    let mut h = Harness::new();
    h.click(h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.));
    let handle = h.ctx.data(|data| data.get_temp::<Pos2>(egui::Id::new((
        "mod-drag-test-source", crate::ultra_params::MIDI_PITCH_START + 1,
    )))).unwrap();
    let rate = h.label("CIRCUIT RATE", |p| p.x < 150.);
    assert!(handle.x > rate.x && (handle.y - rate.y).abs() < 1.);
    assert!(!h.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text().starts_with("MIDI PITCH"))));
    let feedback = egui::pos2(203., 237.);
    h.clear();
    h.drag_source(crate::ultra_params::MIDI_PITCH_START + 1, feedback);
    h.accept_edits();
    h.clear();
    let route = &h.c.routes[0];
    assert_eq!(route.midi_pitch_source.value(), 2);
    assert_eq!(route.motion_source.value(), 0);
    assert_eq!(route.target_index(), 10);
    h.click(h.label("MOD-MATRIX", |p| p.y > 740.));
    h.label("B MIDI Pitch", |p| p.y > 790.);
    h.label("B Feedback", |p| p.y > 790.);
    h.label("+25%", |p| p.y > 790.);
    h.click(h.label("Clear", |p| p.y > 790.));
    h.accept_edits();
    assert_eq!(h.c.routes[0].source_index(), 0);
    assert!(h.c.routes[0].is_empty());
}

#[test]
fn head_arrow_adds_a_local_color_route_without_changing_legacy_source_ids() {
    let mut h = Harness::new();
    h.drag_source(crate::ultra_params::HEAD_SOURCE_START, egui::pos2(329., 509.));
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
    h.drag_source(1, egui::pos2(329., 509.));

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
    let modulation = h.label("MOD-MATRIX", |p| p.y > 740.);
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
fn sidebar_tabs_and_graphs_clear_the_wood_divider() {
    let mut h = Harness::new();
    for tab in ["ENVELOPES", "LFOS", "FILTERS", "COLOR"] {
        h.click(h.label(tab, |p| p.y < 190.));
        for s in &h.shapes {
            match &s.shape {
                egui::Shape::Text(t) if t.pos.x > 1000. && t.pos.y < 185. => {
                    assert!(t.pos.x >= SIDEBAR_LEFT, "{} at {:?}", t.galley.text(), t.pos);
                    assert!(t.pos.x + t.galley.size().x <= SIDEBAR_LEFT + SIDEBAR_WIDTH);
                }
                egui::Shape::Rect(r) if r.fill == INSET && r.rect.width() > 300. && r.rect.top() > 200. => {
                    assert!(r.rect.left() >= SIDEBAR_LEFT, "graph at {:?}", r.rect);
                }
                _ => {}
            }
        }
    }
}

#[test]
fn lfo_graph_edits_only_the_selected_retrigger_phase() {
    let mut h = Harness::new();
    h.click(h.label("LFOS", |p| p.y < 190.));
    h.click(h.label("LFO 2", |p| p.y < 230.));
    let start = egui::pos2(1227., 330.);
    let end = egui::pos2(1307., 330.);
    h.clear();
    h.click(end);
    assert!(h.changes().is_empty());
    let toggle = h.label("RETRIGGER ON MIDI NOTE", |p| p.x > 1000.);
    h.click(toggle);
    h.accept_edits();
    assert!(h.c.lfos[1].retrigger.value());
    assert!(h.changes().iter().all(|(p, _)| *p == h.c.lfos[1].retrigger.as_ptr()));
    h.clear();
    h.frame(start, None);
    h.label("START 0°", |p| p.x > 1000.);
    h.frame(start, Some(true));
    h.frame(end, None);
    h.frame(end, Some(false));
    h.accept_edits();
    assert_eq!(h.c.lfos[1].start_phase.value(), 270.);
    assert!(h.changes().iter().all(|(p, _)| *p == h.c.lfos[1].start_phase.as_ptr()));
    assert_eq!(h.c.lfos[0].start_phase.value(), 0.);
    assert_eq!(h.c.lfos[1].hz.value(), 1.);
}

#[test]
fn lfo_drag_uses_the_extended_destination_and_ignores_a_blank_drop() {
    let mut h = Harness::new();
    let lfos = h.label("LFOS", |p| p.y < 190.);
    h.click(lfos);
    h.drag_source(6, egui::pos2(1410., 710.));
    assert!(h.changes().is_empty());

    h.drag_source(6, egui::pos2(1127., 494.));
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
            state.params[&format!("filter_all_pass_{bank}")],
            ParamValue::Bool(false)
        ));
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
fn envelope_handles_edit_only_the_selected_bank_and_balance_gestures() {
    let mut h = Harness::new();
    let tab = h.label("ENV 2", |p| p.x > 1000. && p.y < 230.);
    h.click(tab);
    let params = [
        h.c.envelopes[1].attack.as_ptr(),
        h.c.envelopes[1].decay.as_ptr(),
        h.c.envelopes[1].sustain.as_ptr(),
        h.c.envelopes[1].release.as_ptr(),
    ];
    for (i, handle) in ["A", "D", "S", "R"].into_iter().enumerate() {
        let point = h.label(handle, |p| p.x > 1040. && (230. ..425.).contains(&p.y));
        let delta = if i == 2 { Vec2::new(0., -18.) } else { Vec2::new(6., 0.) };
        h.clear();
        h.frame(point, None);
        h.frame(point, Some(true));
        h.frame(point + delta, None);
        h.frame(point + delta, Some(false));
        let events = h.host.0.lock().unwrap().clone();
        assert!(events.iter().all(|&(_, p, _)| p == params[i]));
        assert_eq!(events.first().unwrap().0, 0);
        assert_eq!(events.last().unwrap().0, 2);
        assert!(events.iter().any(|&(op, _, v)| op == 1 && v > 0.));
        h.accept_edits();
        h.frame(Pos2::ZERO, None);
        let moved = h.label(handle, |p| p.x > 1040. && (230. ..425.).contains(&p.y));
        assert!(moved.distance(point + delta) < 0.5, "{handle}: {point:?} -> {moved:?}");
    }
    assert_eq!(h.c.envelopes[0].attack.value(), 0.01);
    assert_eq!(h.c.envelopes[0].sustain.value(), 0.7);
    let e = &h.c.envelopes[1];
    assert!(e.attack.value() > 0.01 && e.decay.value() > 0.2 && e.release.value() > 0.3);
    assert!(e.sustain.value() > 0.7);
}

#[test]
fn decay_handle_edits_time_and_level_together() {
    let mut h = Harness::new();
    let point = h.label("D", |p| p.x > 1040. && (230. ..425.).contains(&p.y));
    h.clear();
    h.frame(point, None);
    h.frame(point, Some(true));
    h.frame(point + Vec2::new(8., 20.), None);
    h.frame(point + Vec2::new(8., 20.), Some(false));
    h.accept_edits();
    let e = &h.c.envelopes[0];
    assert!(e.decay.value() > 0.2);
    assert!(e.sustain.value() < 0.7);
    assert_eq!(e.attack.value(), 0.01);
    assert_eq!(e.release.value(), 0.3);
    assert!(h.changes().iter().all(|(param, _)| {
        *param == e.decay.as_ptr() || *param == e.sustain.as_ptr()
    }));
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
    let attack = h.label("ATTACK", |p| p.x > 1000.) + Vec2::new(0., 72. * 0.7);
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
fn icosik_uses_transform_mode_and_preserves_a_partial_mix() {
    let mut h = Harness::new();
    let switch = egui::pos2(329., 105.);
    h.click(h.label("COLOR", |p| p.x > 1000. && p.y < 195.));
    let dial = egui::pos2(1092., 460.);
    h.click(switch);
    h.accept_edits();
    h.clear();
    h.frame(dial, None);
    h.label("0.0 %", |p| p.distance(dial + Vec2::new(0., 62. * crate::ui::COLOR_DIAL_SCALE)) < 1.);
    h.frame(dial, Some(true));
    let drag = dial - Vec2::new(0., 60.);
    h.frame(drag, None);
    h.frame(drag, Some(false));
    h.accept_edits();
    h.clear();
    assert_eq!(h.c.oscillators[0].engine.icosik_mix(), 0.25);
    assert_eq!(h.c.oscillators[1].engine.icosik_mix(), 0.0);
    h.click(switch);
    h.accept_edits();
    h.clear();
    h.frame(dial, None);
    h.label("MIX", |p| p.distance(dial) < 1.);
    assert_eq!(h.c.oscillators[0].engine.icosik_mix(), 0.25);
    h.click(dial);
    h.accept_edits();
    assert_eq!(h.c.oscillators[0].engine.icosik_mix(), 0.0);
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
    h.click(h.label("COLOR", |p| p.x > 1000. && p.y < 195.));
    h.label("ICOSIK", |p| p.x > 1000.);
    h.click(egui::pos2(1092., 460.));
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
fn all_pass_is_independent_per_filter_and_switches_back_to_classic_modes() {
    let mut h = Harness::new();
    h.click(h.label("FILTERS", |p| p.x > 1000. && p.y < 185.));
    h.click(h.label("FILTER B", |p| p.x > 1000. && p.y < 230.));
    h.click(h.label("Low-pass", |p| p.x > 1000. && p.y < 478.));
    h.clear();
    h.click(h.label("All-pass", |p| p.x > 1000.));
    let filter = &h.c.filters[1];
    assert_eq!(h.changes(), vec![(filter.all_pass.as_ptr(), 1.)]);
    h.accept_edits();
    assert_eq!(h.c.filters[0].mode(), 0);
    assert_eq!(filter.mode(), crate::ultra_params::FilterControls::ALL_PASS_MODE);
    h.frame(Pos2::ZERO, None);
    h.click(h.label("All-pass", |p| p.x > 1000. && p.y < 478.));
    h.clear();
    h.click(h.label("High-pass", |p| p.x > 1000.));
    h.accept_edits();
    assert_eq!(h.c.filters[1].mode(), 1);
    assert!(!h.c.filters[1].all_pass.value());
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
fn color_tab_edits_lab_clip_only_on_the_selected_oscillator() {
    let mut h = Harness::new();
    let b = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(b);
    let tab = h.label("COLOR", |p| p.x > 1000. && p.y < 195.);
    h.click(tab);
    assert_eq!(h.state.selected, 1);
    h.clear();

    for (i, title) in ["ICOSIK", "8D", "21 COLORS", "SUBHEX"].into_iter().enumerate() {
        let center = egui::pos2(1092. + i as f32 * 90., 460.);
        let label = h.label(title, |_| true);
        assert!(label.distance(center - Vec2::new(0., 62. * crate::ui::COLOR_DIAL_SCALE)) < 1.);
    }
    for title in ["DYN", "LAB", "MOTH", "ORDER"] {
        h.label(title, |p| p.x < 1000. && p.y < 190.);
    }
    h.label("SU(3)", |p| p.x < 1000.);
    h.label("CNOT", |p| p.x < 1000.);

    let enable = h.label("ENABLED", |p| p.x > 1000. && p.y < 235.);
    h.click(enable);
    assert_eq!(
        h.changes(),
        vec![(h.c.oscillators[1].engine.lab_clip_enabled.as_ptr(), 1.0)]
    );

    let engine = &h.c.oscillators[1].engine;
    let offsets = [
        (engine.lab_clip_l.as_ptr(), "L* OFFSET", 1117.),
        (engine.lab_clip_a.as_ptr(), "a* OFFSET", 1227.),
        (engine.lab_clip_b.as_ptr(), "b* OFFSET", 1337.),
    ];
    for (param, label, x) in offsets {
        h.label(label, |p| p.x > x - 40. && p.x < x + 40.);
        h.clear();
        let start = Pos2::new(x, 300.);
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
    h.click(h.label("COLOR", |p| p.x > 1000. && p.y < 195.));
    let dial = egui::pos2(1182., 460.);
    h.label("8D", |p| p.distance(dial - Vec2::new(0., 62. * crate::ui::COLOR_DIAL_SCALE)) < 1.);
    h.label("OFF", |p| p.distance(dial) < 1.);
    h.click(dial);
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
fn envelope_drag_targets_the_pitch_dial_instead_of_bend_range() {
    let mut h = Harness::new();
    let dial = egui::pos2(161., 105.);
    h.click(h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.));
    h.clear();
    h.drag_source(1, dial);
    h.accept_edits();
    h.clear();
    assert_eq!(h.c.routes[0].target_index(), crate::ultra_params::PITCH_BEND_START + 1);
    assert_eq!(h.c.routes[0].source_index(), 1);
    let mut runtime = crate::ultra::Runtime::new(48000., &h.c);
    runtime.handle(NoteEvent::NoteOn {
        timing: 0, voice_id: None, channel: 0, note: 69, velocity: 1.,
    }, &h.c);
    let settings = runtime.begin_span(&h.c, &h.d);
    for _ in 0..480 {
        runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
    }
    runtime.publish(&h.c, &h.d);
    h.frame(Pos2::ZERO, None);
    assert_eq!(h.d.engines[1].live_pitch(), Some(48.));
    h.label("+0.00 st", |p| p.distance(dial + Vec2::new(0., 28.)) < 1.);
    assert!(h.range_arc(dial).is_some());
    assert_eq!(h.c.oscillators[1].engine.transpose.value(), 0.);
    assert!(h.d.engines[0].live_pitch().is_none());
    assert!(h.d.engines[2].live_pitch().is_none());
    assert!(h.changes().is_empty());
    h.click(h.label("MOD-MATRIX", |p| p.y > 740.));
    h.label("B Pitch Bend", |p| p.y > 790.);
    h.click(h.label("Clear", |p| p.y > 790.));
    h.accept_edits();
    h.clear();
    let settings = runtime.begin_span(&h.c, &h.d);
    runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
    runtime.publish(&h.c, &h.d);
    h.frame(Pos2::ZERO, None);
    h.label("+0.00 st", |p| p.distance(dial + Vec2::new(0., 28.)) < 1.);
}

#[test]
fn pitch_bend_dial_edits_only_the_active_oscillator() {
    let mut h = Harness::new();
    let tab = h.label("OSCILLATOR B", |p| p.x > 1000. && p.y < 740.);
    h.click(tab);
    h.clear();
    let dial = egui::pos2(161., 105.);
    h.frame(dial, Some(true));
    h.frame(dial - Vec2::new(0., 31.), None);
    h.frame(dial - Vec2::new(0., 31.), Some(false));
    h.accept_edits();
    assert_eq!(h.c.oscillators[0].engine.transpose.value(), 0.0);
    assert_eq!(h.c.oscillators[1].engine.transpose.value(), 12.4);
    assert_eq!(h.c.oscillators[2].engine.transpose.value(), 0.0);
}

#[test]
fn cnot_and_su3_mixing_share_a_target_only_when_their_paths_are_active() {
    let mut h = Harness::new();
    let cnot = egui::pos2(329., 237.);
    let mixing = egui::pos2(203., 373.);
    h.drag_source(1, cnot);
    h.accept_edits();
    h.clear();
    assert_eq!(h.c.routes[0].target_index(), 3);
    h.click(egui::pos2(77., 373.));
    h.accept_edits();
    h.clear();
    h.frame(Pos2::ZERO, None);
    assert!(h.range_arc(cnot).is_none());
    assert!(h.range_arc(mixing).is_some());
    h.drag_source(2, cnot);
    assert!(h.changes().is_empty());
    h.drag_source(2, mixing);
    h.accept_edits();
    assert_eq!(h.c.routes[1].target_index(), 3);
}

#[test]
fn toggles_dim_cnot_at_full_su3_and_restore_the_saved_state() {
    let mut h = Harness::new();
    let su3 = egui::pos2(77., 373.);
    let cnot = egui::pos2(329., 237.);
    h.click(cnot);
    h.accept_edits();
    h.clear();
    h.click(su3);
    h.accept_edits();
    h.clear();
    h.frame(cnot, None);
    h.label("OFF", |p| p.distance(cnot) < 1.);
    assert!(h.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Circle(circle) if circle.center == cnot && circle.fill == Color32::from_black_alpha(155))));
    h.click(cnot);
    assert!(h.changes().is_empty());
    h.click(su3);
    h.accept_edits();
    h.clear();
    h.frame(cnot, None);
    h.label("OFF", |p| p.distance(cnot) < 1.);
    h.click(cnot);
    assert_eq!(h.changes(), vec![(h.c.oscillators[0].engine.cnot.as_ptr(), 1.)]);
}

#[test]
fn mix_knobs_dim_cnot_only_at_full_su3() {
    let mut h = Harness::new();
    let su3 = egui::pos2(77., 373.);
    h.click(su3);
    h.accept_edits();
    h.clear();
    h.click(egui::pos2(329., 105.));
    h.accept_edits();
    h.clear();
    h.frame(su3, None);
    h.label("100.0 %", |p| p.distance(su3 + Vec2::new(0., 62.)) < 1.);
    let cnot = h.label("CNOT", |p| p.x < 400.);
    let mixing = h.label("SU3 MIXING", |p| p.x < 400.);
    assert!(cnot.distance(egui::pos2(329., 175.)) < 1.);
    assert!(mixing.distance(egui::pos2(203., 311.)) < 1.);
    let position = egui::pos2(cnot.x, 237.);
    let param = h.c.oscillators[0].engine.cnot.as_ptr();
    h.label("100.0 %", |p| p.distance(position + Vec2::new(0., 62.)) < 1.);
    let mix_center = egui::pos2(203., 373.);
    let mix_param = h.c.oscillators[0].engine.su3_mix.as_ptr();
    let base = h.c.oscillators[0].engine.su3_mix.value();
    h.knob_tip(position);
    h.knob_tip(mix_center);
    h.frame(mix_center, Some(true));
    h.frame(mix_center - Vec2::new(0., 24.), None);
    h.frame(mix_center - Vec2::new(0., 24.), Some(false));
    assert!(!h.changes().is_empty());
    assert!(h.changes().iter().all(|&(target, _)| target == mix_param));
    h.accept_edits();
    assert!(h.c.oscillators[0].engine.su3_mix.value() > base);
    h.clear();
    assert!(!h.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "CNOT CONTROL")));

    h.frame(position, None);
    assert!(h.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Circle(circle) if circle.center == position && circle.fill == Color32::from_black_alpha(155))));
    h.frame(position, Some(true));
    let drag = position + Vec2::new(0., 60.);
    h.frame(drag, None);
    h.frame(drag, Some(false));
    assert!(h.changes().is_empty());
    let blend = &h.c.oscillators[0].engine.engine_blend;
    unsafe { blend.as_ptr().set_normalized_value(0.999); }
    h.frame(position, None);
    h.frame(position, Some(true));
    h.frame(drag, None);
    h.frame(drag, Some(false));
    let edits = h.changes();
    assert!(edits.iter().any(|&(p, v)| p == param && v > 0. && v < 1.), "{edits:?}");
    assert!(edits.iter().all(|&(p, _)| p == param));
    h.accept_edits();
    h.clear();
    h.click(egui::pos2(329., 105.));
    h.accept_edits();
    h.clear();
    h.frame(position, None);
    h.label("MIX", |p| p.distance(position) < 1.);
    assert_eq!(h.c.oscillators[0].engine.cnot.value(), edits.last().unwrap().1);
}

#[test]
fn ultra_su3_switch_selects_blend_knob_and_edits_the_existing_engine() {
    let mut h = Harness::new();
    let switch = egui::pos2(329., 105.);
    let dial = egui::pos2(77., 373.);
    h.label("OFF", |p| p.distance(dial) < 1.);
    for target in [4, 5] {
        assert!(!h.c.modulation_target_available(target));
    }
    for (title, center) in [
        ("SU3 MIXING", egui::pos2(203., 373.)),
        ("SU3 TWIST", egui::pos2(329., 373.)),
        ("SU3 INPUT", egui::pos2(77., 509.)),
    ] {
        h.label(title, |p| p.distance(center - Vec2::new(0., 62.)) < 1.);
        assert!(h.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Circle(circle) if circle.center == center && circle.fill == Color32::from_black_alpha(155))));
        h.frame(center, Some(true));
        h.frame(center - Vec2::new(0., 24.), None);
        h.frame(center - Vec2::new(0., 24.), Some(false));
        h.drag_source(1, center);
        assert!(h.changes().is_empty(), "{title} must be inactive while SU3 is off");
    }
    h.label("DRY / WET", |p| p.distance(egui::pos2(203., 447.)) < 1.);
    h.label("OUTPUT", |p| p.distance(egui::pos2(329., 447.)) < 1.);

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
    let cnot = h.label("CNOT", |p| p.x < 400.);
    let mixing = h.label("SU3 MIXING", |p| p.x < 400.);
    assert!(cnot.distance(egui::pos2(329., 175.)) < 1.);
    assert!(mixing.distance(egui::pos2(203., 311.)) < 1.);
    h.click(egui::pos2(cnot.x, 237.));
    assert_eq!(h.changes(), vec![(h.c.oscillators[0].engine.cnot.as_ptr(), 0.)]);
    h.accept_edits();
    h.clear();
    h.label("SU3 TWIST", |p| p.distance(egui::pos2(329., 311.)) < 1.);
    h.label("SU3 INPUT", |p| p.distance(egui::pos2(77., 447.)) < 1.);
    assert!(!h.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Circle(circle) if circle.fill == Color32::from_black_alpha(155))));
    assert!(h.c.modulation_target_available(4));
    assert!(h.c.modulation_target_available(5));
    assert!(!h.c.modulation_target_available(12));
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
fn head_and_lfo_ranges_stay_fixed_across_fast_samples_and_sum_with_signed_depth() {
    let mut h = Harness::new();
    let center = egui::pos2(203., 237.);
    let initial = h.knob_tip(center);
    h.drag_source(crate::ultra_params::HEAD_SOURCE_START, center);
    h.accept_edits();
    h.clear();
    h.click(h.label("LFOS", |p| p.y < 190.));
    h.drag_source(5, center);
    h.accept_edits();
    h.clear();
    for (row, depth) in [-0.2, 0.1].into_iter().enumerate() {
        let amount = &h.c.routes[row].amount;
        unsafe { amount.as_ptr().set_normalized_value(amount.preview_normalized(depth)); }
    }
    let routing = Routing::new(&h.c, &h.d, None);
    let param = &h.c.oscillators[0].engine.feedback;
    let [low, high] = routing.knob_range(2).unwrap().endpoints(param, param.value());
    assert!((low - 0.35).abs() < 1e-6 && (high - 0.75).abs() < 1e-6);
    h.frame(Pos2::ZERO, None);
    let arc = h.range_arc(center).unwrap();
    for value in [0.1_f32, 1., 0.3, 0.8] {
        h.d.engines[0].effective_feedback.store(value.to_bits(), Ordering::Relaxed);
        h.frame(Pos2::ZERO, None);
        assert_eq!(h.range_arc(center).unwrap(), arc);
        assert_eq!(h.knob_tip(center), initial);
        h.label("65.0 %", |p| p.distance(center + Vec2::new(0., 62.)) < 2.);
    }
    assert!(h.changes().is_empty());
}

#[test]
fn local_envelope_shows_feedback_range_without_editing_its_base() {
    use crate::ultra::Runtime;
    for mode in [crate::SynthesisMode::Original, crate::SynthesisMode::Su3] {
        for trigger in 0..=2 {
            let mut h = Harness::new();
            let bank = &mut h.c.oscillators[0];
            bank.trigger = IntParam::new("Trigger", trigger, IntRange::Linear { min: 0, max: 2 });
            Arc::get_mut(&mut bank.engine).unwrap().mode = EnumParam::new("Engine", mode);
            h.frame(Pos2::ZERO, None);
            let dial = egui::pos2(203., 237.);
            let initial = h.knob_tip(dial);
            let saved = if mode == crate::SynthesisMode::Su3 {
                h.c.oscillators[0].engine.su3_feedback.value()
            } else {
                h.c.oscillators[0].engine.feedback.value()
            };
            h.drag_source(1, dial);
            h.accept_edits();
            h.clear();
            assert_eq!(h.c.routes[0].target_index(), 2);
            let mut runtime = Runtime::new(48000., &h.c);
            let on = NoteEvent::NoteOn {
                timing: 0, voice_id: None, channel: 0, note: 60, velocity: 1.,
            };
            runtime.handle(on, &h.c);
            let settings = runtime.begin_span(&h.c, &h.d);
            for _ in 0..480 {
                runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
            }
            runtime.publish(&h.c, &h.d);
            h.frame(Pos2::ZERO, None);
            assert_eq!(h.d.engines[0].live_feedback(), Some(1.));
            assert!(h.d.engines[1].live_feedback().is_none());
            assert_eq!(h.knob_tip(dial), initial);
            assert!(h.range_arc(dial).is_some());
            h.label(&format!("{:.1} %", saved * 100.), |p| p.distance(dial + Vec2::new(0., 62.)) < 2.);
            assert!(h.changes().is_empty());

            // Removing the source removes its range immediately.
            unsafe { h.c.routes[0].source.as_ptr().set_normalized_value(0.); }
            let settings = runtime.begin_span(&h.c, &h.d);
            runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
            runtime.publish(&h.c, &h.d);
            h.frame(Pos2::ZERO, None);
            assert_eq!(h.d.engines[0].live_feedback(), None);
            assert!(h.range_arc(dial).is_none());
            assert_eq!(h.knob_tip(dial), initial);
            let engine = &h.c.oscillators[0].engine;
            let base = if mode == crate::SynthesisMode::Su3 {
                engine.su3_feedback.value()
            } else {
                engine.feedback.value()
            };
            assert_eq!(base, saved);
        }
    }
}

#[test]
fn local_modulation_shows_engine_and_lfo_ranges_without_writing_the_base() {
    let mut h = Harness::new();
    let bank = &mut h.c.oscillators[0];
    bank.trigger = IntParam::new("Trigger", 0, IntRange::Linear { min: 0, max: 2 });
    let engine = Arc::get_mut(&mut bank.engine).unwrap();
    engine.mode = EnumParam::new("Engine", crate::SynthesisMode::Su3);
    engine.su3_wet = FloatParam::new("Wet", 0.5, FloatRange::Linear { min: 0., max: 1. });
    h.click(h.label("LFOS", |p| p.y < 185.));
    let dials = [egui::pos2(77., 237.), egui::pos2(203., 509.), egui::pos2(329., 373.), egui::pos2(77., 509.), egui::pos2(1127., 494.)];
    let tip = |h: &Harness, dial: Pos2| h.scaled_knob_tip(dial, if dial.x > 1000. { 0.75 } else { 1. });
    let initial = dials.map(|dial| tip(&h, dial));
    for (i, target) in [1, 6, 4, 5, LFO_TARGET_START].into_iter().enumerate() {
        let route = &h.c.routes[i];
        let (legacy, extended) = ModRoute::target_values(target);
        unsafe {
            route.source.as_ptr().set_normalized_value(route.source.preview_normalized(1));
            route.target.as_ptr().set_normalized_value(route.target.preview_normalized(legacy));
            route.extended_target.as_ptr().set_normalized_value(route.extended_target.preview_normalized(extended));
            route.amount.as_ptr().set_normalized_value(route.amount.preview_normalized(0.4));
        }
    }
    h.clear();
    let mut runtime = crate::ultra::Runtime::new(48000., &h.c);
    runtime.handle(NoteEvent::NoteOn {
        timing: 0, voice_id: None, channel: 0, note: 60, velocity: 1.,
    }, &h.c);
    let settings = runtime.begin_span(&h.c, &h.d);
    for _ in 0..480 {
        runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
    }
    runtime.publish(&h.c, &h.d);
    h.frame(Pos2::ZERO, None);
    for (dial, base) in dials.into_iter().zip(initial) {
        assert_eq!(tip(&h, dial), base);
        assert!(h.range_arc(dial).is_some(), "range at {dial:?}");
    }
    assert!(h.changes().is_empty());
    h.d.clear_modulated_knobs();
    h.frame(Pos2::ZERO, None);
    assert_eq!(dials.map(|dial| tip(&h, dial)), initial);
}

#[test]
fn ultra_output_displays_live_level_and_edits_the_saved_base() {
    let mut h = Harness::new();
    let live = &h.d.engines[0].effective_output;
    live.store(0.21_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    h.frame(Pos2::ZERO, None);
    h.label("21.0 %", |p| {
        (p.x - 329.0).abs() < 1.0 && (p.y - 571.0).abs() < 2.0
    });
    h.d.engines[0]
        .effective_output
        .store(0.0_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    h.frame(Pos2::ZERO, None);
    h.label("0.0 %", |p| {
        (p.x - 329.0).abs() < 1.0 && (p.y - 571.0).abs() < 2.0
    });
    assert!(h.changes().is_empty());

    h.d.engines[0]
        .effective_output
        .store(0.21_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    let start = Pos2::new(329., 509.);
    let finish = Pos2::new(329., 485.);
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
fn filter_dry_wet_edits_and_routes_only_the_selected_bank() {
    let mut h = Harness::new();
    h.click(h.label("FILTERS", |p| p.y < 185.));
    h.click(h.label("FILTER B", |p| p.y < 230.));
    let dial = h.label("DRY / WET", |p| p.x > 1000.) + Vec2::new(0., 72. * 0.85);
    h.clear();
    h.frame(dial, None);
    h.frame(dial, Some(true));
    let half = dial + Vec2::new(0., 120.);
    h.frame(half, None);
    h.frame(half, Some(false));
    h.accept_edits();
    h.clear();
    assert_eq!(h.c.filters[1].wet.value(), 0.5);
    assert_eq!(h.c.filters[0].wet.value(), 1.);
    h.drag_source(9, dial);
    h.accept_edits();
    assert_eq!(h.c.routes[0].target_index(), crate::ultra_params::FILTER_WET_START + 1);
}

#[test]
fn response_graph_edits_cutoff_and_resonance_of_the_selected_bank() {
    let mut h = Harness::new();
    h.click(h.label("FILTERS", |p| p.y < 185.));
    h.click(h.label("FILTER B", |p| p.y < 230.));
    h.clear();
    let start = egui::pos2(1150., 350.);
    let end = egui::pos2(1250., 320.);
    h.frame(start, None);
    h.frame(start, Some(true));
    h.frame(end, None);
    h.frame(end, Some(false));
    let bank = &h.c.filters[1];
    let edits = h.changes();
    assert!(edits.iter().any(|&(p, _)| p == bank.cutoff.as_ptr()));
    assert!(edits.iter().any(|&(p, _)| p == bank.resonance.as_ptr()));
    assert!(edits.iter().all(|&(p, _)| p == bank.resonance.as_ptr() || p == bank.cutoff.as_ptr()));
    assert_eq!(h.host.0.lock().unwrap().iter().filter(|e| e.0 == 0).count(), 2);
    assert_eq!(h.host.0.lock().unwrap().iter().filter(|e| e.0 == 2).count(), 2);
}

#[test]
fn ultra_filter_knobs_show_each_banks_modulation_and_drag_from_base() {
    let mut h = Harness::new();
    let filters = h.label("FILTERS", |p| p.y < 200.);
    h.click(filters);
    let cutoff = egui::pos2(SIDEBAR_LEFT + SIDEBAR_WIDTH / 6., 535.);
    let resonance = egui::pos2(1227., 535.);
    let base_pointers = [h.scaled_knob_tip(cutoff, 0.85), h.scaled_knob_tip(resonance, 0.85)];
    for (slot, value) in
        h.d.filter_values
            .iter()
            .zip([300.0_f32, 0.75, 2700.0, 0.25])
    {
        slot.store(value.to_bits(), Ordering::Relaxed);
    }
    h.frame(Pos2::ZERO, None);
    h.label("300.0 Hz", |p| {
        p.distance(cutoff + Vec2::new(0., 70. * 0.85)) < 2.0
    });
    h.label("0.75", |p| p.distance(resonance + Vec2::new(0., 70. * 0.85)) < 2.0);
    let a_pointers = [h.scaled_knob_tip(cutoff, 0.85), h.scaled_knob_tip(resonance, 0.85)];
    assert!(a_pointers
        .iter()
        .zip(base_pointers)
        .all(|(a, base)| a.distance(base) > 10.0));

    let bank_b = h.label("FILTER B", |p| p.x > 1000. && p.y < 240.);
    h.click(bank_b);
    h.label("2700.0 Hz", |p| {
        p.distance(cutoff + Vec2::new(0., 70. * 0.85)) < 2.0
    });
    h.label("0.25", |p| p.distance(resonance + Vec2::new(0., 70. * 0.85)) < 2.0);
    assert!(h.scaled_knob_tip(cutoff, 0.85).distance(a_pointers[0]) > 1.0);
    assert!(h.scaled_knob_tip(resonance, 0.85).distance(a_pointers[1]) > 1.0);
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
fn modulation_rate_ranges_allow_audio_frequencies_and_slow_sweeps() {
    let c = UltraControls::default();
    for rate in [&c.lfos[0].hz, &c.oscillators[0].fm_rate, &c.oscillators[0].ring_rate] {
        assert_eq!(rate.preview_plain(1.), 20_000.);
        assert!((rate.preview_plain(0.5) - rate.value()).abs() < 0.001);
    }
    assert!(crate::ultra_modulation::max_modulator_hz(32000.) < 16000.);
}

#[test]
fn shared_lfo_is_selectable_in_both_source_menus() {
    let mut h = Harness::new();
    for tab in ["FM", "RING MOD"] {
        h.click(h.label(tab, |p| p.y > 740.));
        h.clear();
        let source = |p: Pos2| p.x > 750. && p.x < 1000. && p.y > 650.;
        h.click(h.label("Sine", source));
        h.click(h.label("LFO 2", source));
        h.accept_edits();
        h.clear();
        h.frame(Pos2::ZERO, None);
        h.label("LFO 2", source);
        assert!(!h.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text() == "B RATE")));
    }
    assert_eq!(h.c.oscillators[1].fm_source.value(), crate::ultra_params::FM_LFO_START + 1);
    assert_eq!(h.c.oscillators[1].ring_lfo.value(), 2);
}

#[test]
fn fm_source_selects_the_destination_and_exposes_only_sine_rate_for_sine() {
    let mut h = Harness::new();
    h.click(h.label("FM", |p| p.y > 740.));
    let rate = h.label("B RATE", |p| p.y > 740.) + Vec2::new(0., 72.);
    h.clear();
    h.drag_source(9, rate);
    h.accept_edits();
    assert_eq!(h.c.routes[0].target_index(), crate::ultra_params::FM_SINE_START + 3);
    h.clear();
    h.click(h.label("Sine", |p| p.x > 750. && p.x < 1000. && p.y > 650.));
    h.click(h.label("Oscillator A", |p| p.x > 750. && p.x < 1000. && p.y > 650.));
    h.accept_edits();
    h.clear();
    h.frame(Pos2::ZERO, None);
    assert_eq!(h.c.oscillators[1].fm_source.value(), 2);
    assert_eq!(h.c.oscillators[0].fm_source.value(), crate::ultra_params::FM_SINE);
    assert!(!h.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "B RATE")));
    h.label("B FM", |p| p.y > 740.);
}

#[test]
fn ultra_cross_mod_knob_tracks_live_depth_and_edits_the_saved_base() {
    let mut h = Harness::new();
    let tab = h.label("FM", |p| p.y > 740.);
    h.click(tab);
    unsafe {
        h.c.oscillators[1].fm_source.as_ptr().set_normalized_value(
            h.c.oscillators[1].fm_source.preview_normalized(2),
        );
    }
    h.frame(Pos2::ZERO, None);
    let center = egui::pos2(646., 858.);
    assert!((h.knob_tip(center).x - center.x).abs() < 0.01);

    for value in [2400.0_f32, -1200.0, 0.0] {
        h.d.fm_depths[0].store(value.to_bits(), Ordering::Relaxed);
        h.frame(Pos2::ZERO, None);
        h.label(&format!("{value:.1} Hz"), |p| {
            p.distance(egui::pos2(646., 928.)) < 1.0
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
fn envelope_routes_to_ring_rate_and_shows_only_the_selected_lane_range() {
    let mut h = Harness::new();
    h.click(h.label("RING MOD", |p| p.y > 740.));
    let dial = h.label("B RATE", |p| p.y > 740.) + Vec2::new(0., 72.);
    let initial = h.knob_tip(dial);
    let original = h.c.oscillators[1].ring_rate.value();
    h.clear();
    h.drag_source(1, dial);
    h.accept_edits();
    h.clear();
    assert_eq!(h.c.routes[0].target_index(), crate::ultra_params::RING_RATE_START + 1);
    let mut runtime = crate::ultra::Runtime::new(48000., &h.c);
    runtime.handle(NoteEvent::NoteOn {
        timing: 0, voice_id: None, channel: 0, note: 60, velocity: 1.,
    }, &h.c);
    let settings = runtime.begin_span(&h.c, &h.d);
    for _ in 0..4800 {
        runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
    }
    runtime.publish(&h.c, &h.d);
    h.frame(Pos2::ZERO, None);
    assert!(h.d.ring_value(1, 1).unwrap() > original);
    assert!(h.d.ring_value(0, 1).is_none());
    assert!(h.d.ring_value(2, 1).is_none());
    assert_eq!(h.knob_tip(dial), initial);
    assert!(h.range_arc(dial).is_some());
    assert_eq!(h.c.oscillators[1].ring_rate.value(), original);
    assert!(h.changes().is_empty());

    h.click(h.label("MOD-MATRIX", |p| p.y > 740.));
    h.label("B Ring rate", |p| p.y > 790.);
    h.click(h.label("Clear", |p| p.y > 790.));
    h.accept_edits();
    h.clear();
    assert_eq!(h.c.routes[0].target_index(), 0);
    let settings = runtime.begin_span(&h.c, &h.d);
    runtime.frame_prepared([0.; 2], &h.c, &settings, 120.);
    runtime.publish(&h.c, &h.d);
    h.click(h.label("RING MOD", |p| p.y > 740.));
    assert_eq!(h.knob_tip(dial), initial);
}

#[test]
fn ultra_ring_depth_bypass_and_source_are_independent_controls() {
    let mut h = Harness::new();
    let tab = h.label("RING MOD", |p| p.y > 740.);
    h.click(tab);
    h.clear();
    let mix = h.label("B MIX", |p| p.y > 740.) + Vec2::new(0., 72.);
    h.frame(mix, Some(true));
    h.frame(mix - Vec2::new(0., 24.), None);
    h.frame(mix - Vec2::new(0., 24.), Some(false));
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
    let rate = h.label("B RATE", |p| p.y > 740.);
    let center = rate + Vec2::new(0., 72.);
    h.frame(center, Some(true));
    h.frame(center - Vec2::new(0., 24.), None);
    h.frame(center - Vec2::new(0., 24.), Some(false));
    let changes = h.changes();
    assert!(!changes.is_empty());
    assert!(changes.iter().all(|&(p, _)| p == h.c.oscillators[1].ring_rate.as_ptr()));
    h.clear();
    let source = h.label("Sine", |p| p.x > 750. && p.x < 1000. && p.y > 740.);
    h.click(source);
    let alternate = h.label("Oscillator C", |p| p.x > 750. && p.x < 1000. && p.y > 650.);
    h.click(alternate);
    assert_eq!(
        h.changes(),
        vec![
            (h.c.oscillators[1].ring_source.as_ptr(), 1.),
            (h.c.oscillators[1].ring_sine.as_ptr(), 0.),
        ]
    );
    h.accept_edits();
    h.clear();
    h.frame(Pos2::ZERO, None);
    assert!(!h.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text() == "B RATE")));
    let source = h.label("Oscillator C", |p| p.x > 750. && p.x < 1000. && p.y > 740.);
    h.click(source);
    let sine = h.label("Sine", |p| p.x > 750. && p.x < 1000. && p.y > 650.);
    h.click(sine);
    assert_eq!(h.changes(), vec![(h.c.oscillators[1].ring_sine.as_ptr(), 1.)]);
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
fn circuit_menu_edits_the_chosen_bank_and_loads_reference_patches(){
    let mut h=Harness::new();
    let filters=h.label("FILTERS",|p|p.x>1000.&&p.y<185.);
    h.click(filters);
    let b=h.label("FILTER B",|p|p.x>1000.&&p.y<230.);
    h.click(b);
    let mode=h.label("Low-pass",|p|p.x>1000.&&p.y<478.);
    h.click(mode);
    for design in &crate::circuit::DESIGNS { h.label(design.name,|p|p.x>1000.); }
    let arc=h.label("Arc",|p|p.x>1000.);
    h.clear();
    h.click(arc);
    h.accept_edits();
    h.frame(Pos2::ZERO,None);
    h.frame(Pos2::ZERO,None);
    assert_eq!(h.c.filters[1].circuit.value(),1);
    assert_eq!(h.c.filters[0].circuit.value(),0);
    let drive = h.label("Circuit drive", |p| p.x > 1000.);
    h.clear();
    let center = drive + Vec2::new(0., 72. * 0.46);
    let saved = h.scaled_knob_tip(center, 0.46);
    h.drag_source(crate::ultra_params::HEAD_SOURCE_START, center);
    h.accept_edits();
    assert_eq!(h.c.routes[0].target_index(), crate::circuit_params::first(1, 0) + 2);
    h.d.circuit_values[1][2].store(1.0_f32.to_bits(), Ordering::Relaxed);
    h.frame(Pos2::ZERO, None);
    assert_eq!(h.scaled_knob_tip(center, 0.46), saved);
    assert!(h.range_arc(center).is_some());
    h.clear();
    h.click(h.label("Preset", |p| p.x > 1000.));
    let preset=h.label("Flashover",|_|true);
    h.clear();
    h.click(preset);
    h.accept_edits();
    for (ctrl,&v) in h.c.filters[1].banks[0].controls.iter().zip(crate::circuit::DESIGNS[0].patches[2].values){
        assert!((ctrl.value.value()-v).abs()<0.001,"{} != {v}",ctrl.value.value());
    }
}

#[test]
fn every_spectral_panel_exposes_window_choices_with_host_gestures() {
    for kind in 0..4 {
        let mut h = Harness::new();
        let filters = h.label("FILTERS", |p| p.x > 1000. && p.y < 185.);
        h.click(filters);
        let b = h.label("FILTER B", |p| p.x > 1000. && p.y < 230.);
        h.click(b);
        let mode = h.label("Low-pass", |p| p.x > 1000. && p.y < 478.);
        h.click(mode);
        let choice = h.label(crate::ultra_params::SPECTRAL_NAMES[kind], |p| p.x > 1000.);
        h.clear();
        h.click(choice);
        h.accept_edits();
        assert_eq!(h.c.filters[1].spectral_kind().unwrap() as usize, kind);
        assert_eq!(h.c.filters[0].spectral_kind(), None);
        h.frame(Pos2::ZERO, None);
        h.frame(Pos2::ZERO, None);
        let count = if kind == 2 { 8 } else { 9 };
        let target = crate::ultra_params::spectral_start(1, h.c.filters[1].spectral_kind().unwrap());
        let trim = h.label("Wet trim", |p| p.x > 1000. && p.y > 400.);
        h.clear();
        h.drag_source(9, trim + Vec2::new(0., 72. * 0.46));
        h.accept_edits();
        assert_eq!(h.c.routes[0].target_index(), target + count - 1);
        h.clear();
        h.label("Analysis window", |_| true);
        let action = h.label(["Reset learning", "Reset motion", "Zero gravity", "Flatten time"][kind], |_| true);
        assert!(action.x < 1390. && action.y < 405., "action outside panel at {action:?}");
        let combo = h.label("2048 samples", |_| true);
        h.click(combo);
        h.label("1024 samples", |_| true);
        let small = h.label("512 samples", |_| true);
        h.clear();
        h.click(small);
        let p = match kind {
            0 => &h.c.filters[1].surprise.window,
            1 => &h.c.filters[1].thermal.window,
            2 => &h.c.filters[1].gravity.window,
            _ => &h.c.filters[1].temporal.window,
        };
        assert_eq!(h.changes(), vec![(p.as_ptr(), p.preview_normalized(0))]);
        let events = h.host.0.lock().unwrap();
        assert_eq!(
            events.iter().map(|e| e.0).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
    }
}

#[test]
fn macro_and_seq_handles_create_independent_live_matrix_connections(){
 let mut h=Harness::new();let at=h.label("MACROS",|p|p.y<200.);h.click(at);
 h.drag_source(35,egui::pos2(329.,509.));h.accept_edits();h.clear();
 assert_eq!(h.c.routes[0].source_index(),35);assert_eq!(h.c.routes[0].amount.value(),1.0);
 let at=h.label("SEQ",|p|p.y<200.);h.click(at);h.drag_source(39,egui::pos2(329.,509.));h.accept_edits();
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

#[test]
fn audio_feed_menus_route_to_the_selected_bank() {
    let mut h = Harness::new();
    let input = h.label("INPUT  MID", |p| p.x < 500.);
    h.click(input);
    let envelope = h.label("ENV 2", |p| p.x < 500.);
    h.clear();
    h.click(envelope);
    h.accept_edits();
    assert_eq!(h.c.oscillators[0].audio_feed.value(), 2);
    assert_eq!(h.c.oscillators[1].audio_feed.value(), 0);

    let filters = h.label("FILTERS", |p| p.x > 1000. && p.y < 185.);
    h.click(filters);
    let b = h.label("FILTER B", |p| p.x > 1000. && p.y < 230.);
    h.click(b);
    let routing = h.label("Oscillators", |p| p.x > 1000.);
    let stereo = h.label("Audio input", |p| p.x > 1000.);
    assert!(routing.x < stereo.x);
    assert!(stereo.x < h.label("ENV / LFO / SEQ", |p| p.x > 1000.).x);
    h.clear();
    h.click(stereo);
    h.accept_edits();
    assert_eq!(h.c.filters[0].audio_feed.value(), 0);
    assert_eq!(h.c.filters[1].audio_feed.value(), 1);

    h.clear();
    h.click(routing);
    h.accept_edits();
    assert_eq!(h.c.filters[1].audio_feed.value(), 0);

    h.clear();
    h.click(h.label("ENV / LFO / SEQ", |p| p.x > 1000.));
    h.click(h.label("LFO 1", |p| p.x > 1000.));
    h.accept_edits();
    assert_eq!(h.c.filters[1].audio_feed.value(), 6);
    assert_eq!(h.c.filters[0].audio_feed.value(), 0);
}
