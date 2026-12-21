//! Pointer regression coverage for the Soda pad in the Ultra center visualizer.
use super::*;
use std::sync::Mutex;

#[derive(Default)]
struct Host(Mutex<Vec<(u8, ParamPtr, f32)>>);

impl GuiContext for Host {
    fn plugin_api(&self) -> PluginApi {
        PluginApi::Vst3
    }

    fn request_resize(&self) -> bool {
        true
    }

    unsafe fn raw_begin_set_parameter(&self, param: ParamPtr) {
        self.0.lock().unwrap().push((0, param, 0.));
    }

    unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, value: f32) {
        self.0.lock().unwrap().push((1, param, value));
        // The host applies each edit immediately, as the embedded rack does.
        // Controls stay alive in the harness for every recorded pointer.
        param.set_normalized_value(value);
    }

    unsafe fn raw_end_set_parameter(&self, param: ParamPtr) {
        self.0.lock().unwrap().push((2, param, 0.));
    }

    fn get_state(&self) -> PluginState {
        PluginState {
            version: "soda-pad-test".into(),
            params: Default::default(),
            fields: Default::default(),
        }
    }

    fn set_state(&self, _: PluginState) {}
}

struct Harness {
    ctx: egui::Context,
    controls: Arc<Controls>,
    state: State,
    host: Host,
    tick: u32,
    visual: Rect,
}

impl Harness {
    fn new(gate: f32) -> Self {
        let controls = Arc::new(Controls::default());
        let gate_param = controls.engines.floats(Engine::Soda)[13];
        unsafe {
            gate_param
                .as_ptr()
                .set_normalized_value(gate_param.preview_normalized(gate));
        }
        let mut harness = Self {
            ctx: Default::default(),
            controls,
            state: State {
                engine: Engine::Soda as usize,
                ..Default::default()
            },
            host: Default::default(),
            tick: 0,
            visual: Rect::from_min_size(Pos2::new(454., 114.), Vec2::new(558., 560.)),
        };
        // egui resolves hit testing from the previous frame's widgets.
        harness.frame(Pos2::ZERO, None, true);
        harness.frame(Pos2::ZERO, None, true);
        harness
    }

    fn pos(&self, x: f32, y: f32) -> Pos2 {
        let pad = self.visual.shrink2(Vec2::new(8., 25.));
        pad.min + Vec2::new(x * pad.width(), y * pad.height())
    }

    fn frame(&mut self, pos: Pos2, pressed: Option<bool>, editable: bool) {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let setter = ParamSetter::new(&self.host);
        let patch = patch_for(&self.controls, Engine::Soda);
        let _ = self.ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 980.))),
                time: Some(self.tick as f64 / 60.),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        soda_pad(
                            ui,
                            &mut self.state,
                            &self.controls,
                            editable.then_some(&setter),
                            self.visual,
                            patch,
                        );
                    });
            },
        );
        self.tick += 1;
    }

    fn changes(&self) -> Vec<(ParamPtr, f32)> {
        self.host
            .0
            .lock()
            .unwrap()
            .iter()
            .filter_map(|&(kind, param, value)| (kind == 1).then_some((param, value)))
            .collect()
    }

    fn assert_host_gestures_balanced(&self) {
        let events = self.host.0.lock().unwrap();
        assert_eq!(events.len() % 3, 0);
        for gesture in events.chunks_exact(3) {
            assert_eq!((gesture[0].0, gesture[1].0, gesture[2].0), (0, 1, 2));
            assert_eq!(gesture[0].1, gesture[1].1);
            assert_eq!(gesture[1].1, gesture[2].1);
        }
    }
}

#[test]
fn center_soda_pad_keeps_original_log_cycle_and_vertical_pressure_mapping() {
    let mut h = Harness::new(0.);
    h.frame(h.pos(0.5, 0.5), Some(true), true);
    // Independent reference values distinguish the original logarithmic
    // pressure-cycle law from a linear or reversed XY replacement.
    for (x, y, cycle, pressure) in [
        (0.5, 0.5, (2001f32.sqrt() - 1.) * 0.5, 70.),
        (0., 0., 0., 140.),
        (1., 1., 1000., 0.),
        (0.25, 0.75, (2001f32.sqrt().sqrt() - 1.) * 0.5, 35.),
        (-0.1, 1.1, 0., 0.),
        (1.1, -0.1, 1000., 140.),
    ] {
        h.frame(h.pos(x, y), None, true);
        let params = h.controls.engines.floats(Engine::Soda);
        assert!(
            (params[0].value() - cycle).abs() < 0.002,
            "cycle at ({x}, {y})"
        );
        assert!(
            (params[1].value() - pressure).abs() < 0.002,
            "pressure at ({x}, {y})"
        );
        assert!((h.state.values[0].unwrap() - cycle).abs() < 0.002);
        assert!((h.state.values[1].unwrap() - pressure).abs() < 0.002);
        let changes = h.changes();
        let last = &changes[changes.len() - 2..];
        assert_eq!(last[0].0, params[0].as_ptr());
        assert_eq!(last[1].0, params[1].as_ptr());
        assert!((last[0].1 - params[0].preview_normalized(cycle)).abs() < 1e-5);
        assert!((last[1].1 - params[1].preview_normalized(pressure)).abs() < 1e-5);
    }
    h.frame(h.pos(0.5, 0.5), Some(false), true);
    h.assert_host_gestures_balanced();
}

#[test]
fn center_soda_pad_temporarily_holds_then_restores_both_original_gate_settings() {
    for original in [0., 1.] {
        let mut h = Harness::new(original);
        let gate = h.controls.engines.floats(Engine::Soda)[13].as_ptr();
        h.frame(h.pos(0.4, 0.6), Some(true), true);
        assert_eq!(h.state.soda_pad_gate, Some(original));
        assert_eq!(h.controls.engines.floats(Engine::Soda)[13].value(), 1.);
        assert_eq!(h.state.values[13], Some(1.));

        h.frame(h.pos(0.8, 0.2), None, true);
        h.frame(h.pos(-0.2, 1.2), None, true);
        assert_eq!(
            h.state.soda_pad_gate,
            Some(original),
            "drag must retain the pre-press setting"
        );
        assert_eq!(h.changes().iter().filter(|(p, _)| *p == gate).count(), 1);

        // Releasing outside the pad must restore Hold just like an inside release.
        h.frame(h.pos(-0.2, 1.2), Some(false), true);
        assert_eq!(h.state.soda_pad_gate, None);
        assert_eq!(
            h.controls.engines.floats(Engine::Soda)[13].value(),
            original
        );
        assert_eq!(h.state.values[13], Some(original));
        let gate_changes: Vec<_> = h
            .changes()
            .into_iter()
            .filter(|(p, _)| *p == gate)
            .collect();
        assert_eq!(gate_changes, vec![(gate, 1.), (gate, original)]);
        let released_count = h.changes().len();
        h.frame(Pos2::ZERO, None, true);
        assert_eq!(h.changes().len(), released_count, "restoration occurs once");
        h.assert_host_gestures_balanced();
    }
}

#[test]
fn pending_soda_release_targets_soda_after_engine_change_without_touching_new_lane_values() {
    for original in [0., 1.] {
        let mut h = Harness::new(original);
        h.frame(h.pos(0.35, 0.65), Some(true), true);
        let soda_gate = h.controls.engines.floats(Engine::Soda)[13].as_ptr();
        let change_count = h.changes().len();

        h.state.engine = Engine::Moonshine as usize;
        h.state.values = std::array::from_fn(|i| Some(0.125 + i as f32));
        let new_lane_values = h.state.values;
        let moonshine_before = patch_for(&h.controls, Engine::Moonshine).values;
        let setter = ParamSetter::new(&h.host);
        release_soda_pad(&mut h.state, &h.controls, Some(&setter));

        assert_eq!(h.state.soda_pad_gate, None);
        assert_eq!(
            h.state.values, new_lane_values,
            "Soda restoration must not edit the selected lane's value cache"
        );
        assert_eq!(
            patch_for(&h.controls, Engine::Moonshine).values,
            moonshine_before
        );
        assert_eq!(
            h.controls.engines.floats(Engine::Soda)[13].value(),
            original
        );
        assert_eq!(&h.changes()[change_count..], &[(soda_gate, original)]);

        release_soda_pad(&mut h.state, &h.controls, Some(&setter));
        assert_eq!(h.changes().len(), change_count + 1, "cleanup is idempotent");
        h.assert_host_gestures_balanced();
    }
}

#[test]
fn soda_preview_pad_does_not_edit_parameters_or_capture_hold() {
    let mut h = Harness::new(0.);
    let before = patch_for(&h.controls, Engine::Soda).values;
    h.frame(h.pos(0.3, 0.7), Some(true), false);
    h.frame(h.pos(0.8, 0.2), None, false);
    h.frame(h.pos(0.8, 0.2), Some(false), false);
    assert!(h.changes().is_empty());
    assert_eq!(h.state.soda_pad_gate, None);
    assert_eq!(patch_for(&h.controls, Engine::Soda).values, before);
}
