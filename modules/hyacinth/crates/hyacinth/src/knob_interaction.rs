//! The same incremental normalized drag used by Color Distortion.
use egui_baseview::egui::{Response, Ui, Vec2};
use nih_plug::prelude::*;

#[derive(Clone, Copy, Default)]
pub(crate) struct KnobState {
    drag: f32,
    wheel_steps: f32,
}
pub(crate) fn wheel(value: f32, delta: f32, steps: Option<usize>, remainder: &mut f32) -> f32 {
    if let Some(steps) = steps.filter(|steps| *steps > 0) {
        *remainder += delta / 40.;
        let whole = remainder.trunc();
        *remainder -= whole;
        let next = (value + whole / steps as f32).clamp(0., 1.);
        if (next == 1. && delta > 0.) || (next == 0. && delta < 0.) { *remainder = 0.; }
        next
    } else {
        (value + delta * 0.001).clamp(0., 1.)
    }
}

pub(crate) fn advance(value: f32, delta: Vec2, scale: f32, fine: bool) -> f32 {
    (value + (delta.x - delta.y) / (scale * if fine { 1800. } else { 240. })).clamp(0., 1.)
}

pub(crate) fn update(
    ui: &Ui,
    response: &Response,
    param: &FloatParam,
    accumulated: &mut KnobState,
    mut normalized: f32,
    scale: f32,
    setter: Option<&ParamSetter>,
) -> (f32, bool) {
    let mut changed = false;
    if response.drag_started() {
        accumulated.drag = normalized;
        accumulated.wheel_steps = 0.;
        if let Some(setter) = setter {
            setter.begin_set_parameter(param);
        }
    }
    if response.dragged() {
        let (delta, fine) = ui.input(|i| (i.pointer.delta(), i.modifiers.shift));
        accumulated.drag = advance(accumulated.drag, delta, scale, fine);
        normalized = accumulated.drag;
        if let Some(setter) = setter {
            setter.set_parameter(param, param.preview_plain(normalized));
        }
        changed = true;
    }
    if response.drag_stopped() {
        if let Some(setter) = setter {
            setter.end_set_parameter(param);
        }
    }
    if response.double_clicked() {
        normalized = param.default_normalized_value();
        if let Some(setter) = setter {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, param.default_plain_value());
            setter.end_set_parameter(param);
        }
        changed = true;
    }
    if response.hovered() && !response.dragged() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0. {
            normalized = wheel(
                normalized,
                scroll,
                param.step_count(),
                &mut accumulated.wheel_steps,
            );
            if let Some(setter) = setter {
                setter.begin_set_parameter(param);
                setter.set_parameter(param, param.preview_plain(normalized));
                setter.end_set_parameter(param);
            }
            changed = true;
        }
    }
    (normalized, changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_color_distortion_drag_and_fine_adjustment() {
        let a = advance(0.5, Vec2::new(24., 0.), 1., false);
        assert!((a - 0.6).abs() < 1e-6);
        assert!((advance(0.5, Vec2::new(0., -24.), 1., false) - a).abs() < 1e-6);
        assert_eq!(advance(a, Vec2::ZERO, 1., true), a);
        let b = advance(a, Vec2::new(0., -18.), 1., true);
        assert!((b - 0.61).abs() < 1e-6);
        assert_eq!(advance(b, Vec2::ZERO, 1., false), b);
        assert!((advance(b, Vec2::new(-24., 0.), 1., false) - 0.51).abs() < 1e-6);
        assert_eq!(
            advance(0.5, Vec2::new(24., 0.), 2., false),
            advance(0.5, Vec2::new(12., 0.), 1., false)
        );
    }
    #[test]
    fn discrete_wheel_accumulates_small_motion_and_changes_exact_steps() {
        let mut remainder = 0.;
        assert_eq!(wheel(0., 10., Some(4), &mut remainder), 0.);
        assert_eq!(wheel(0., 10., Some(4), &mut remainder), 0.);
        assert_eq!(wheel(0., 20., Some(4), &mut remainder), 0.25);
        assert_eq!(wheel(0.25, -40., Some(4), &mut remainder), 0.);
        assert!((wheel(0.5, 40., None, &mut remainder) - 0.54).abs() < 1e-6);
        assert_eq!(wheel(1., 100., Some(4), &mut remainder), 1.);
        assert_eq!(wheel(1., -40., Some(4), &mut remainder), 0.75);
    }
    #[test]
    fn reversing_at_an_endpoint_responds_immediately() {
        let top = advance(0.9, Vec2::new(1000., 0.), 1., false);
        assert_eq!(top, 1.);
        assert!(advance(top, Vec2::new(-1., 0.), 1., false) < 1.);
        let bottom = advance(0.1, Vec2::new(-1000., 0.), 1., false);
        assert_eq!(bottom, 0.);
        assert!(advance(bottom, Vec2::new(1., 0.), 1., false) > 0.);
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    use egui_baseview::egui::{self, Pos2, Rect, Sense};
    #[derive(Default)]
    struct Host(std::sync::Mutex<Vec<(u8, f32)>>);
    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {
            self.0.lock().unwrap().push((0, 0.));
        }
        unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, value: f32) {
            self.0.lock().unwrap().push((1, value));
        }
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {
            self.0.lock().unwrap().push((2, 0.));
        }
        fn get_state(&self) -> PluginState {
            PluginState {
                version: "test".into(),
                params: Default::default(),
                fields: Default::default(),
            }
        }
        fn set_state(&self, _: PluginState) {}
    }
    fn frame(
        ctx: &egui::Context,
        param: &FloatParam,
        drag: &mut KnobState,
        setter: Option<&ParamSetter>,
        time: f64,
        pos: Pos2,
        pressed: Option<bool>,
        fine: bool,
        scroll: f32,
    ) -> (f32, bool) {
        let modifiers = egui::Modifiers {
            shift: fine,
            ..Default::default()
        };
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            });
        }
        if scroll != 0. {
            events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0., scroll),
                modifiers,
            });
        }
        let mut result = (0.5, false);
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(240.))),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = ui.interact(
                        Rect::from_min_max(Pos2::new(50., 50.), Pos2::new(180., 180.)),
                        egui::Id::new("knob"),
                        Sense::click_and_drag(),
                    );
                    // Deliberately stale host value: dragging must use its accumulator.
                    result = update(ui, &response, param, drag, 0.5, 1., setter);
                });
            },
        );
        result
    }
    #[test]
    fn fine_mode_changes_mid_drag_without_jump_and_host_gestures_balance() {
        let ctx = egui::Context::default();
        let p = FloatParam::new("test", 0.2, FloatRange::Linear { min: 0., max: 1. });
        let host = Host::default();
        let setter = ParamSetter::new(&host);
        let mut drag = KnobState::default();
        let mut run = |t, x, down, fine| {
            frame(
                &ctx,
                &p,
                &mut drag,
                Some(&setter),
                t,
                Pos2::new(x, 100.),
                down,
                fine,
                0.,
            )
        };
        run(0., 100., None, false);
        run(0.02, 100., Some(true), false);
        assert!((run(0.04, 124., None, false).0 - 0.6).abs() < 1e-6);
        assert!((run(0.06, 124., None, true).0 - 0.6).abs() < 1e-6);
        assert!((run(0.08, 142., None, true).0 - 0.61).abs() < 1e-6);
        assert!((run(0.10, 142., None, false).0 - 0.61).abs() < 1e-6);
        assert!((run(0.12, 118., None, false).0 - 0.51).abs() < 1e-6);
        run(0.14, 118., Some(false), false);
        let events = host.0.lock().unwrap();
        assert_eq!(events.iter().filter(|(k, _)| *k == 0).count(), 1);
        assert_eq!(events.iter().filter(|(k, _)| *k == 2).count(), 1);
        assert!((events.iter().rev().find(|(k, _)| *k == 1).unwrap().1 - 0.51).abs() < 1e-6);
    }
    #[test]
    fn ordinary_click_does_nothing_and_double_click_restores_default() {
        let ctx = egui::Context::default();
        let p = FloatParam::new("choice", 0.2, FloatRange::Linear { min: 0., max: 1. });
        let mut drag = KnobState::default();
        let pos = Pos2::new(100., 100.);
        frame(&ctx, &p, &mut drag, None, 0., pos, None, false, 0.);
        frame(&ctx, &p, &mut drag, None, 0.02, pos, Some(true), false, 0.);
        assert!(!frame(&ctx, &p, &mut drag, None, 0.04, pos, Some(false), false, 0.).1);
        frame(&ctx, &p, &mut drag, None, 0.1, pos, Some(true), false, 0.);
        let result = frame(&ctx, &p, &mut drag, None, 0.12, pos, Some(false), false, 0.);
        assert!(result.1);
        assert!((result.0 - 0.2).abs() < 1e-6);
    }
    #[test]
    fn scroll_does_not_fight_an_active_drag() {
        let ctx = egui::Context::default();
        let p = FloatParam::new("test", 0.5, FloatRange::Linear { min: 0., max: 1. });
        let mut drag = KnobState::default();
        for (t, x, down) in [
            (0., 100., None),
            (0.02, 100., Some(true)),
            (0.04, 124., None),
        ] {
            frame(
                &ctx,
                &p,
                &mut drag,
                None,
                t,
                Pos2::new(x, 100.),
                down,
                false,
                0.,
            );
        }
        let result = frame(
            &ctx,
            &p,
            &mut drag,
            None,
            0.06,
            Pos2::new(124., 100.),
            None,
            false,
            100.,
        );
        assert!((result.0 - 0.6).abs() < 1e-6);
    }
}
