use crate::{Controls, DisplayState};
use egui_baseview::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use hyacinth_dsp::engines::Engine;
use hyacinth_dsp::{Material, Params, Renderer, Snapshot};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;
const INK: Color32 = Color32::from_rgb(56, 37, 68);
const IVORY: Color32 = Color32::from_rgb(240, 224, 199);
const LAV: Color32 = Color32::from_rgb(191, 167, 225);
const TEAL: Color32 = Color32::from_rgb(143, 204, 197);
pub(crate) const MOD_ARC: Color32 = Color32::from_rgb(21, 115, 113);
const MOD_POINTER: Color32 = Color32::from_rgb(165, 248, 223);
pub struct UiState {
    engines: crate::engine_ui::State,
    board: crate::patchboard::State,
    texture: Option<egui::TextureHandle>,
    drag: [crate::knob_interaction::KnobState; 7],
    preview_values: [Option<f32>; 7],
    preview_running: Option<bool>,
    preview_sustain: Option<bool>,
    preview: Renderer,
    snapshot: Snapshot,
    last_time: Option<f64>,
}
impl Default for UiState {
    fn default() -> Self {
        let mut preview = Renderer::new(48000.);
        let snapshot = preview.snapshot();
        Self {
            engines: Default::default(),
            board: Default::default(),
            texture: None,
            drag: [crate::knob_interaction::KnobState::default(); 7],
            preview_values: [None; 7],
            preview_running: None,
            preview_sustain: None,
            preview,
            snapshot,
            last_time: None,
        }
    }
}

impl UiState {
    #[cfg(feature = "embedded")]
    pub(crate) fn release_soda_pad(&mut self, controls: &Controls, setter: Option<&ParamSetter>) {
        crate::engine_ui::workspace::release_soda_pad(&mut self.engines, controls, setter);
    }

    #[cfg(feature = "embedded")]
    pub(crate) fn release_audition_key(&mut self, controls: &Controls, display: &DisplayState) {
        use hyacinth_dsp::engines::{Action, Engine};

        let current = Engine::from_index(controls.engine.value() as usize);
        if let Some((engine, note)) = self.engines.take_audition_note(current) {
            let _ = display.engine_actions.push((engine, Action::Note(note, false, 0.0)));
        }
        let Some(note) = self.board.take_audition_note() else { return };
        let Ok(bus) = display.bus.read() else { return };
        if let Some(bus) = bus.as_ref() {
            let _ = bus.commands.push(crate::worker::Command::TimedBoard(
                Action::Note(note, false, 0.0), 0,
            ));
        }
    }
}

#[cfg(all(test, feature = "embedded"))]
#[test]
fn releases_held_engine_audition_note_when_hidden() {
    use hyacinth_dsp::engines::{Action, Engine};

    let mut state = UiState::default();
    let controls = Controls::default();
    let display = DisplayState::default();
    state.engines.note = Some(60);
    state.release_audition_key(&controls, &display);
    assert!(state.engines.note.is_none());
    assert!(matches!(
        display.engine_actions.pop(),
        Some((Engine::Memory, Action::Note(60, false, 0.0)))
    ));
    state.release_audition_key(&controls, &display);
    assert!(display.engine_actions.is_empty());
}

pub(crate) fn ceramic_texture(ctx: &egui::Context, name: &str) -> egui::TextureHandle {
    artwork_texture(ctx, name, include_bytes!("../assets/hyacinth-panel.png"))
}

pub(crate) fn artwork_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let image = image::load_from_memory(bytes).expect("Hyacinth's Blender artwork");
    let limit = ctx.input(|input| input.max_texture_side) as u32;
    let rgba = if image.width().max(image.height()) > limit {
        image
            .resize(limit, limit, image::imageops::FilterType::Triangle)
            .into_rgba8()
    } else {
        image.into_rgba8()
    };
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}

#[cfg(feature = "embedded")]
pub(crate) fn ultra_ceramic_knob(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("hyacinth-ultra-ceramic-knob");
    if let Some(texture) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return texture;
    }
    let texture = artwork_texture(
        ctx,
        "Original Hyacinth ceramic",
        include_bytes!("../assets/hyacinth-ultra-knob.png"),
    );
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

#[cfg(feature = "embedded")]
pub(crate) fn draw_ultra_engine_controls(
    ui: &mut egui::Ui,
    state: &mut UiState,
    controls: &Controls,
    display: &DisplayState,
    setter: Option<&ParamSetter>,
    routing: Option<(&crate::ultra_mod_drag::Routing<'_>, usize)>,
) {
    crate::engine_ui::workspace::draw_controls(
        ui,
        &mut state.engines,
        &mut state.board,
        controls,
        display,
        setter,
        routing,
    );
}

#[cfg(feature = "embedded")]
pub(crate) fn draw_ultra_engine_visual(
    ui: &mut egui::Ui,
    state: &mut UiState,
    controls: &Controls,
    display: &DisplayState,
    setter: Option<&ParamSetter>,
) {
    display.read(&mut state.snapshot);
    crate::engine_ui::workspace::draw_visual(
        ui, &mut state.engines, controls, display, setter, state.snapshot,
    );
}

fn text(p: &egui::Painter, at: Pos2, size: f32, s: &str, c: Color32) {
    p.text(at, Align2::CENTER_CENTER, s, FontId::proportional(size), c);
}
fn toggle(
    param: &BoolParam,
    value: bool,
    setter: Option<&ParamSetter>,
    preview: &mut Option<bool>,
) {
    if let Some(s) = setter {
        s.begin_set_parameter(param);
        s.set_parameter(param, value);
        s.end_set_parameter(param);
    } else {
        *preview = Some(value);
    }
}
fn command(bits: u32, state: &mut UiState, d: &DisplayState, setter: Option<&ParamSetter>) {
    if setter.is_some() {
        d.actions.fetch_or(bits, Ordering::Release);
    } else {
        if bits & 128 != 0 {
            state.preview.reset();
        }
        if bits & 64 != 0 {
            state.preview.quiet();
        }
        for i in 0..6 {
            if bits & (1 << i) != 0 {
                state.preview.strike(i);
            }
        }
    }
}
fn button(ui: &mut egui::Ui, o: Pos2, z: f32, x: f32, label: &str, on: bool) -> bool {
    let r = Rect::from_center_size(o + Vec2::new(x, 604.) * z, Vec2::new(182., 31.) * z);
    let response = ui.interact(r, ui.id().with(label), Sense::click());
    let p = ui.painter();
    p.rect_filled(
        r,
        5. * z,
        if on {
            INK
        } else if response.hovered() {
            Color32::from_rgb(190, 164, 207)
        } else {
            Color32::from_rgba_unmultiplied(86, 61, 100, 30)
        },
    );
    p.rect_stroke(
        r,
        5. * z,
        Stroke::new(z, INK.gamma_multiply(0.6)),
        egui::StrokeKind::Inside,
    );
    text(p, r.center(), 11. * z, label, if on { IVORY } else { INK });
    response.clicked()
}
fn knob(
    ui: &mut egui::Ui,
    o: Pos2,
    z: f32,
    id: usize,
    param: &FloatParam,
    label: &str,
    state: &mut UiState,
    display: &DisplayState,
    setter: Option<&ParamSetter>,
) {
    let center = o + Vec2::new(112. + id as f32 * 146., 486.) * z;
    let rect = Rect::from_center_size(center, Vec2::splat(78. * z));
    let response = ui.interact(rect, ui.id().with(id), Sense::click_and_drag());
    let base = if setter.is_some() {
        param.unmodulated_normalized_value()
    } else {
        state.preview_values[id].unwrap_or(param.unmodulated_normalized_value())
    };
    let (base, changed) = crate::knob_interaction::update(
        ui,
        &response,
        param,
        &mut state.drag[id],
        base,
        z,
        setter,
    );
    if changed && setter.is_none() {
        state.preview_values[id] = Some(base);
    }
    let live = setter.and_then(|_| modulation_value(display, Engine::Memory, id + 1, param));
    let editing = changed || response.dragged();
    let painter = ui.painter();
    state.engines.activity.draw(ui, id + 1, center, 37. * z);
    let normalized = draw_knob_pointer(painter, center, z, base, live, editing);
    text(painter, center + Vec2::new(0., 60. * z), 11. * z, label, INK);
    let describe_value = |normalized| memory_knob_value(id, param.preview_plain(normalized));
    text(
        painter,
        center + Vec2::new(0., 80. * z),
        12. * z,
        &describe_value(normalized),
        if live.is_some() && !editing {
            MOD_ARC
        } else {
            INK
        },
    );
    let gestures = "Drag up or right to increase. Shift: fine control. Double-click: default. Scroll to adjust.";
    let tooltip = if let Some(live) = live {
        format!(
            "{}\nLive: {} · Base: {}\n{gestures}",
            param.name(),
            describe_value(live),
            describe_value(base)
        )
    } else {
        format!("{}\n{gestures}", param.name())
    };
    response.on_hover_text(tooltip);
}

pub(crate) fn memory_knob_value(id: usize, value: f32) -> String {
    match id {
        0 => format!("{value:.0} / s"),
        4 if value < 1e-6 => "Hold memory".into(),
        4 => format!(
            "{:.1} s half-time",
            std::f32::consts::LN_2 / (3. * value * value)
        ),
        5 => format!("{value:.3}"),
        _ => format!("{:.0}%", value * 100.),
    }
}

pub(crate) fn modulation_value(
    display: &DisplayState,
    engine: Engine,
    index: usize,
    parameter: &FloatParam,
) -> Option<f32> {
    let live = display.engine_modulation_value(engine, index)?;
    live.is_finite()
        .then(|| parameter.preview_normalized(live).clamp(0., 1.))
}

/// Draw the effective pointer and a fixed mark at the saved position.
/// During a gesture the pointer shows the base and the outer arc still shows modulation.
pub(crate) fn draw_knob_pointer(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    base: f32,
    live: Option<f32>,
    editing: bool,
) -> f32 {
    let direction = |value: f32| {
        Vec2::angled(std::f32::consts::PI * 0.75 + value * std::f32::consts::PI * 1.5)
    };
    let shown = if editing { base } else { live.unwrap_or(base) };
    let pointer = direction(shown);
    painter.line_segment(
        [center + pointer * 12. * scale, center + pointer * 23. * scale],
        Stroke::new(
            2.5 * scale,
            if live.is_some() && !editing {
                MOD_POINTER
            } else {
                IVORY
            },
        ),
    );
    for index in 0..11 {
        let tick = direction(index as f32 / 10.);
        painter.line_segment(
            [center + tick * 39. * scale, center + tick * 42. * scale],
            Stroke::new(scale, INK.gamma_multiply(0.55)),
        );
    }
    if let Some(live) = live {
        let start = direction(base);
        let end = direction(live);
        if (live - base).abs() > 0.002 {
            let arc = (0..=24)
                .map(|step| {
                    let point = base + (live - base) * step as f32 / 24.;
                    center + direction(point) * 37. * scale
                })
                .collect();
            painter.add(egui::Shape::line(arc, Stroke::new(2. * scale, MOD_ARC)));
        }
        painter.line_segment(
            [center + start * 40. * scale, center + start * 45. * scale],
            Stroke::new(1.5 * scale, INK),
        );
        painter.line_segment(
            [center + end * 34. * scale, center + end * 40. * scale],
            Stroke::new(2. * scale, MOD_ARC),
        );
    }
    shown
}

#[cfg(test)]
#[test]
fn live_knob_pointer_tracks_modulation_but_drag_readout_uses_base() {
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let center = Pos2::new(100., 100.);
            let painter = ui.painter();
            assert_eq!(draw_knob_pointer(painter, center, 1., 0.2, Some(0.8), false), 0.8);
            assert_eq!(draw_knob_pointer(painter, center, 1., 0.2, Some(0.8), true), 0.2);
            assert_eq!(draw_knob_pointer(painter, center, 1., 0.2, None, false), 0.2);
        });
    });
    let modulation_arcs = output.shapes.iter().filter(|shape| {
        matches!(&shape.shape, egui::Shape::Path(path) if path.points.len() == 25)
    });
    assert_eq!(modulation_arcs.count(), 2);
}

fn preview_params(c: &Controls, state: &UiState) -> Params {
    let p = c.dsp();
    let floats = c.floats();
    let v: [f64; 7] = std::array::from_fn(|i| {
        state.preview_values[i]
            .map(|x| floats[i].preview_plain(x) as f64)
            .unwrap_or(floats[i].value() as f64)
    });
    Params {
        running: state.preview_running.unwrap_or(p.running),
        sustain: state.preview_sustain.unwrap_or(p.sustain),
        rate: v[0],
        drive: v[1],
        yield_resistance: v[2],
        coupling: v[3],
        recovery: v[4],
        loss: v[5],
        level: v[6],
    }
}
pub fn draw(
    ctx: &egui::Context,
    state: &mut UiState,
    c: &Controls,
    d: &DisplayState,
    setter: &ParamSetter,
    _: bool,
) {
    draw_panel(ctx, state, c, d, Some(setter));
}
pub fn draw_panel(
    ctx: &egui::Context,
    state: &mut UiState,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| draw_inside(ui, state, c, d, setter));
}

pub(crate) fn draw_memory_field(
    p: &egui::Painter,
    at: &impl Fn(f32, f32) -> Pos2,
    z: f32,
    s: Snapshot,
) {
    let mut material = Material::default();
    material.rest = s.rest;
    material.hard = s.hard;
    material.equilibrium(s.coupling.max(0.));
    let mut points = [Pos2::ZERO; 8];
    let mut eq = [Pos2::ZERO; 8];
    for i in 0..8 {
        let x = 100. + i as f32 * 900. / 7.;
        points[i] = at(
            x,
            280. - if i > 0 && i < 7 {
                (s.x[i - 1] as f32).clamp(-1.15, 1.15) * 52.
            } else {
                0.
            },
        );
        eq[i] = at(
            x,
            280. - if i > 0 && i < 7 {
                (material.shape[i - 1] as f32).clamp(-1.15, 1.15) * 52.
            } else {
                0.
            },
        );
    }
    for j in 0..7 {
        let a = points[j];
        let b = points[j + 1];
        let hard = s.hard[j] as f32;
        let color = Color32::from_rgb(
            (162. + 80. * hard) as u8,
            (199. - 40. * hard) as u8,
            (214. - 112. * hard) as u8,
        );
        let dx = b - a;
        let len = dx.length().max(1.);
        let normal = Vec2::new(-dx.y, dx.x) / len;
        let pts: Vec<_> = (0..=30)
            .map(|i| {
                let t = i as f32 / 30.;
                let offset = if i == 0 || i == 30 {
                    0.
                } else {
                    (i as f32 * std::f32::consts::FRAC_PI_2).sin() * 4. * z
                };
                a + dx * t + normal * offset
            })
            .collect();
        p.add(egui::Shape::line(
            pts,
            Stroke::new((1.5 + hard * 1.5) * z, color),
        ));
        let delta = eq[j + 1] - eq[j];
        for k in 0..12 {
            let t = k as f32 / 12.;
            p.line_segment(
                [eq[j] + delta * t, eq[j] + delta * (t + 0.035)],
                Stroke::new(0.7 * z, LAV.gamma_multiply(0.35)),
            );
        }
        let x = 100. + j as f32 * 900. / 7.;
        p.rect_filled(
            Rect::from_min_size(at(x, 351.), Vec2::new(115., 4.) * z),
            2. * z,
            LAV.gamma_multiply(0.12),
        );
        p.rect_filled(
            Rect::from_min_size(at(x, 351.), Vec2::new(115. * hard, 4.) * z),
            2. * z,
            color,
        );
    }
    for i in 0..8 {
        let point = points[i];
        p.circle_filled(
            point,
            if i == 0 || i == 7 { 4. * z } else { 8. * z },
            if i == 2 {
                Color32::from_rgb(240, 202, 148)
            } else {
                IVORY
            },
        );
        if i > 0 && i < 7 {
            text(
                p,
                point + Vec2::new(0., 21. * z),
                9. * z,
                if i == 2 {
                    "motor"
                } else {
                    ["1", "2", "3", "4", "5", "6"][i - 1]
                },
                LAV,
            );
        }
    }
    let scope: Vec<_> = (0..128)
        .map(|i| {
            at(
                82. + i as f32 * 936. / 127.,
                389. - (s.scope[(s.scope_pos + i) % 128] * 2.).clamp(-1., 1.) * 12.,
            )
        })
        .collect();
    p.add(egui::Shape::line(scope, Stroke::new(z, TEAL)));
}

pub fn draw_inside(
    ui: &mut egui::Ui,
    state: &mut UiState,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
) {
    let ctx = ui.ctx().clone();
    let preview_material = setter.is_none().then(|| preview_params(c, state));
    crate::engine_ui::header(
        ui,
        &mut state.engines,
        &mut state.board,
        c,
        d,
        setter,
        preview_material,
    );
    if crate::patchboard::show(ui, &mut state.board, &mut state.engines, c, d, setter) {
        return;
    }
    if crate::engine_ui::selected(&state.engines, c, setter)
        != hyacinth_dsp::engines::Engine::Memory
    {
        crate::engine_ui::panel(ui, &mut state.engines, c, d, setter);
        return;
    }
    if state.texture.is_none() {
        state.texture = Some(ceramic_texture(&ctx, "Hyacinth lavender ceramic"));
    }
    if setter.is_some() {
        d.read(&mut state.snapshot);
    } else {
        let p = preview_params(c, state);
        state.preview.configure(p);
        let now = ctx.input(|i| i.time);
        let elapsed = state.last_time.map(|t| now - t).unwrap_or(0.);
        state.last_time = Some(now);
        for _ in 0..((elapsed.clamp(0., 0.05) * 48000.) as usize) {
            state.preview.step();
        }
        state.snapshot = state.preview.snapshot();
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(INK))
        .show_inside(ui, |ui| {
            let rect = ui.max_rect();
            let z = (rect.width() / 1100.).min(rect.height() / 760.);
            let o = rect.center() - Vec2::new(550., 380.) * z;
            let at = |x, y| o + Vec2::new(x, y) * z;
            let p = ui.painter().clone();
            p.image(
                state.texture.as_ref().unwrap().id(),
                Rect::from_min_size(o, Vec2::new(1100., 760.) * z),
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                Color32::WHITE,
            );
            text(&p, at(550., 77.), 38. * z, "h y a c i n t h", INK);
            text(
                &p,
                at(550., 116.),
                10. * z,
                "M E M O R Y   M A T E R I A L",
                INK.gamma_multiply(0.8),
            );
            text(
                &p,
                at(550., 197.),
                10. * z,
                "SIX MASSES   /   SEVEN YIELDING LINKS",
                LAV,
            );
            let s = state.snapshot;
            draw_memory_field(&p, &at, z, s);
            let running = if setter.is_some() {
                c.running.value()
            } else {
                state.preview_running.unwrap_or(c.running.value())
            };
            let sustain = if setter.is_some() {
                c.sustain.value()
            } else {
                state.preview_sustain.unwrap_or(c.sustain.value())
            };
            state.engines.activity.refresh(ui, c, d, Engine::Memory, hyacinth_dsp::engines::Patch::new(Engine::Memory), running);
            for (id, (param, label)) in c
                .floats()
                .into_iter()
                .zip([
                    "MATERIAL RATE",
                    "EXCITATION",
                    "YIELD RESISTANCE",
                    "COUPLING",
                    "RECOVERY",
                    "DAMPING",
                    "OUTPUT",
                ])
                .enumerate()
            {
                knob(ui, o, z, id, param, label, state, d, setter);
            }
            if button(
                ui,
                o,
                z,
                160.,
                if running { "RATE: FREE" } else { "RATE: MIDI" },
                running,
            ) {
                toggle(&c.running, !running, setter, &mut state.preview_running);
            }
            if button(ui, o, z, 940., "RESET MATERIAL", false) {
                command(128, state, d, setter);
            }
            let motor_rect = Rect::from_center_size(at(220., 676.), Vec2::new(260., 32.) * z);
            let response = ui.interact(motor_rect, ui.id().with("motor"), Sense::click());
            p.circle_filled(
                at(104., 676.),
                4. * z,
                if sustain {
                    TEAL
                } else {
                    LAV.gamma_multiply(0.25)
                },
            );
            text(
                &p,
                at(220., 676.),
                11. * z,
                if sustain {
                    "SUSTAIN MOTOR  /  ON"
                } else {
                    "SUSTAIN MOTOR  /  OFF"
                },
                IVORY,
            );
            if response.clicked() {
                toggle(&c.sustain, !sustain, setter, &mut state.preview_sustain);
            }
            let hard = s.hard.iter().sum::<f64>() / 7.;
            text(
                &p,
                at(550., 668.),
                12. * z,
                &format!("retained hardening  {:.0}%", hard * 100.),
                IVORY,
            );
            text(
                &p,
                at(550., 691.),
                10. * z,
                &format!("model energy  {:.3}", s.energy),
                LAV,
            );
            let db = if s.peak > 1e-6 {
                format!("{:.1} dBFS", 20. * s.peak.log10())
            } else {
                "silent".into()
            };
            text(&p, at(900., 676.), 13. * z, &db, IVORY);
            let status = if s.fault {
                "Safety stop: Reset material, then lower excitation or rate."
            } else if setter.is_none() {
                "SILENT PREVIEW  /  controls simulate the material without playing audio"
            } else if !running {
                "MIDI mode / play notes to excite the material"
            } else {
                "Free oscillator / manual material rate"
            };
            text(
                &p,
                at(550., 735.),
                11. * z,
                status,
                if s.fault {
                    Color32::from_rgb(255, 190, 160)
                } else {
                    IVORY
                },
            );
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
}
