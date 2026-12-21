//! The board and its closed faceplate edit the same persisted graph.
use crate::{board_store, engine_ui, patch_library, worker, Controls, DisplayState};
use egui_baseview::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use hyacinth_dsp::{
    engines::{specs::NAMES, Action, Engine},
    graph::{self, Face, GraphPatch, Mapping, Route, RouteKind, Signal, Slot},
};
use nih_plug::prelude::*;
use std::sync::Arc;

const INK: Color32 = Color32::from_rgb(45, 34, 55);
const CERAMIC: Color32 = Color32::from_rgb(221, 204, 187);
const LAVENDER: Color32 = Color32::from_rgb(182, 158, 201);
const MINT: Color32 = Color32::from_rgb(130, 192, 172);
const AMBER: Color32 = Color32::from_rgb(232, 178, 116);

#[derive(Default)]
pub struct State {
    pub open: bool,
    selected: usize,
    inspector: usize,
    face: usize,
    dest: usize,
    target: usize,
    route_type: usize,
    signal: usize,
    feedback: bool,
    amount: Option<f64>,
    name: String,
    saved: Vec<String>,
    message: String,
    overwrite: bool,
    drag: Option<(usize, Pos2, Pos2)>,
    cable_start: Option<usize>,
    knob: Option<egui::TextureHandle>,
    face_engine: Option<usize>,
    face_drag: [f32;24],
    face_wheel: [f32;24],
    solo_draft: Option<GraphPatch>,
    note: Option<u8>,
    octave: Option<u8>,
}
impl State {
    #[cfg(feature = "embedded")]
    pub(crate) fn take_audition_note(&mut self) -> Option<u8> {
        self.note.take()
    }
}
fn title(slot: &Slot) -> String {
    format!(
        "{}.{} {}",
        slot.id / 2 + 1,
        if slot.id % 2 == 0 { "L" } else { "R" },
        NAMES[slot.engine]
    )
}
fn front(g: &GraphPatch) -> &Slot {
    g.slots
        .iter()
        .find(|s| s.id == 0)
        .expect("validated front slot")
}
fn find(g: &GraphPatch, id: usize) -> Option<&Slot> {
    g.slots.iter().find(|s| s.id == id)
}
fn signal_label(s: &Signal) -> &'static str {
    match s {
        Signal::Mix => "Stereo / mix",
        Signal::Left => "Left",
        Signal::Right => "Right",
        Signal::Envelope => "Envelope",
        Signal::Displacement => "Displacement",
        Signal::Strain => "Strain",
        Signal::Heat => "Heat",
        Signal::State => "State",
        Signal::Attention => "Attention",
    }
}
fn signals(engine: usize, kind: usize) -> Vec<Signal> {
    let mut v = vec![Signal::Mix, Signal::Left, Signal::Right];
    if kind == 1 {
        v.push(Signal::Envelope);
        match Engine::from_index(engine) {
            Engine::Memory => v.extend([Signal::Displacement, Signal::Strain]),
            Engine::Ember => v.push(Signal::Heat),
            Engine::Garden => v.push(Signal::State),
            Engine::Prism => v.push(Signal::Attention),
            _ => {}
        }
    }
    v
}
fn set_run(c: &Controls, s: Option<&ParamSetter>, state: &mut engine_ui::State, run: bool) {
    if let Some(s) = s {
        s.begin_set_parameter(&c.running);
        s.set_parameter(&c.running, run);
        s.end_set_parameter(&c.running);
    }
    state.running = run;
}
fn apply(
    c: &Controls,
    setter: Option<&ParamSetter>,
    state: &mut engine_ui::State,
    mut g: GraphPatch,
) -> Result<(), String> {
    board_store::complete_params(&mut g)?;
    let slot = front(&g);
    let e = Engine::from_index(slot.engine);
    for i in 0..graph::specs(slot.engine).len() {
        let norm = board_store::captured_value(&g, slot, i);
        if let Some(s) = setter {
            board_store::set_host_face(c, e, i, norm, s);
        } else {
            state.values[i] = Some(graph::denormalize(slot.engine, i, norm) as f32);
        }
    }
    if let Some(s) = setter {
        s.begin_set_parameter(&c.engine);
        s.set_parameter(&c.engine, slot.engine as i32);
        s.end_set_parameter(&c.engine);
    }
    state.engine = slot.engine;
    c.board.replace(Some(g))
}
pub fn header_button(
    ui: &mut egui::Ui,
    st: &mut State,
    eng: &mut engine_ui::State,
    c: &Controls,
    setter: Option<&ParamSetter>,
    preview_material: Option<hyacinth_dsp::Params>,
) {
    let e = engine_ui::selected(eng, c, setter);
    let active = c.board.active(e);
    if ui
        .button(if active && st.open {
            "Close faceplate"
        } else {
            "Open patchboard"
        })
        .clicked()
    {
        if !active {
            let g = st
                .solo_draft
                .take()
                .filter(|g| front(g).engine == e as usize)
                .unwrap_or_else(|| {
                    let mut g =
                        board_store::from_current(c, e, setter.is_none().then_some(&eng.values));
                    if let Some(p) = preview_material.filter(|_| e == Engine::Memory) {
                        eng.running = p.running;
                        g.slots[0].params = vec![
                            p.sustain as u8 as f64,
                            p.rate,
                            p.drive,
                            p.yield_resistance,
                            p.coupling,
                            p.recovery,
                            p.loss,
                            p.level,
                        ];
                        for (v, s) in g.slots[0].params.iter_mut().zip(graph::specs(0)) {
                            *v = v.clamp(s.lo, s.hi);
                        }
                    }
                    g
                });
            st.name = g.name.clone();
            st.selected = 0;
            st.face = 0;
            st.note = None;
            if let Err(e) = c.board.replace(Some(g)) {
                st.message = e;
                return;
            }
        }
        st.open = !(active && st.open);
        if st.open {
            match patch_library::list() {
                Ok(names) => st.saved = names,
                Err(err) => st.message = err.to_string(),
            }
        }
    }
}
pub fn show(
    ui: &mut egui::Ui,
    st: &mut State,
    eng: &mut engine_ui::State,
    c: &Controls,
    d: &DisplayState,
    setter: Option<&ParamSetter>,
) -> bool {
    let e = engine_ui::selected(eng, c, setter);
    if !c.board.active(e) {
        return false;
    }
    let Some(mut g) = c.board.snapshot() else {
        return false;
    };
    if st.selected >= g.layers * 2 {
        st.selected = 0;
    }
    if setter.is_none() && eng.preview.is_none() {
        eng.preview = Some(worker::Worker::with_board(48000., c.board.clone()));
    }
    let bus = if setter.is_some() {
        d.bus.read().ok().and_then(|b| b.clone())
    } else {
        eng.preview.as_ref().map(|p| p.bus.clone())
    };
    if setter.is_none() {
        if let Some(bus) = &bus {
            let slot = front(&g);
            let mut patch = hyacinth_dsp::engines::Patch::new(e);
            for i in 0..slot.params.len() {
                patch.values[i] =
                    graph::denormalize(slot.engine, i, board_store::captured_value(&g, slot, i));
            }
            let mut material = c.dsp();
            if e == Engine::Memory {
                let p = patch.values;
                material.sustain = p[0] >= 0.5;
                material.rate = p[1];
                material.drive = p[2];
                material.yield_resistance = p[3];
                material.coupling = p[4];
                material.recovery = p[5];
                material.loss = p[6];
                material.level = p[7];
            }
            material.running = eng.running;
            let _ = bus
                .commands
                .push(worker::Command::Configure(worker::Settings {
                    rate_lock: c.rate_lock.value(),
                    voices: c.voices.value() as usize,
                    voice_amp: None,
                    free_note: Some(c.free_note.value() as u8),
                    engine: e,
                    patch,
                    material,
                    running: eng.running,
                    epoch: 0,
                    rhythm: slot.rhythm,
                }));
            while bus.audio.pop().is_some() {}
        }
    }
    egui::CentralPanel::default().show_inside(ui, |ui| {
        let mut run = if setter.is_some() {
            c.running.value()
        } else {
            eng.running
        };
        ui.horizontal(|ui| {
            if ui.toggle_value(&mut run, "Free / MIDI").changed() {
                set_run(c, setter, eng, run);
            }
            ui.heading(&g.name);
            ui.separator();
            ui.label(format!(
                "{} layer{} · {} engines",
                g.layers,
                if g.layers == 1 { "" } else { "s" },
                g.slots.len()
            ));
            if ui
                .button("Solo instrument")
                .on_hover_text(
                    "Return to the original instrument panel. Open patchboard to resume this patch.",
                )
                .clicked()
            {
                st.solo_draft = Some(g.clone());
                let _ = c.board.replace(None);
                st.note = None;
                st.open = false;
            }
        });
        if !c.board.active(e) {
            return;
        }
        ui.separator();
        let mut changed = false;
        egui::ScrollArea::vertical()
            .id_salt("patch content")
            .show(ui, |ui| {
                if st.open {
                    let mix = bus.as_ref().and_then(|b| b.mix.try_lock().ok());
                    changed |= board(ui, st, &mut g, mix.as_deref());
                    ui.horizontal(|ui| {
                        for (i, label) in
                            ["Engine", "Cables", "Faceplate mapping", "Preset library"]
                                .into_iter()
                                .enumerate()
                        {
                            ui.selectable_value(&mut st.inspector, i, label);
                        }
                    });
                    ui.separator();
                    match st.inspector {
                        0 => changed |= engine_inspector(ui, st, &mut g, c, setter, eng, &bus),
                        1 => changed |= cables(ui, st, &mut g),
                        2 => changed |= mappings(ui, st, &mut g, c, setter),
                        _ => {
                            library(ui, st, &mut g, c, setter, eng);
                        }
                    }
                } else {
                    if let Some(bus) = &bus { draw_front(ui, bus, e, run); }
                    changed |= faceplate(ui, st, &mut g, c, setter);
                }
                if !st.message.is_empty() {
                    ui.colored_label(AMBER, &st.message);
                }
            });
        if changed {
            if let Err(err) = c.board.replace(Some(g.clone())) {
                st.message = err;
            }
        }
        keyboard(ui, st, eng, c, setter, bus.as_deref());
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    true
}
fn board(
    ui: &mut egui::Ui,
    st: &mut State,
    g: &mut GraphPatch,
    mix: Option<&hyacinth_dsp::engines::View>,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(g.layers < 4, egui::Button::new("Add layer"))
            .clicked()
        {
            g.layers += 1;
            changed = true;
        }
        if ui
            .add_enabled(
                g.layers > 1 && !g.slots.iter().any(|s| s.id / 2 == g.layers - 1),
                egui::Button::new("Remove empty layer"),
            )
            .clicked()
        {
            g.layers -= 1;
            changed = true;
        }
        ui.label("Drag an engine to move it. Drag its output jack to another engine to connect.");
    });
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 220.), Sense::hover());
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, 8., INK);
    let count = g.layers * 2;
    let size = Vec2::new((width / count as f32 - 10.).clamp(65., 150.), 54.);
    let half = size * 0.5 + Vec2::splat(5.);
    let travel = rect.size() - 2. * half;
    let base = |id: usize| {
        Pos2::new(
            rect.left() + width * (id as f32 + 0.5) / count as f32,
            rect.center().y,
        )
    };
    let at = |slot: &Slot| match (slot.x, slot.y) {
        (Some(x), Some(y)) => rect.min + half + Vec2::new(travel.x * x as f32, travel.y * y as f32),
        _ => base(slot.id),
    };
    for layer in 0..g.layers {
        let x = rect.left() + width * (layer as f32 + 0.5) / g.layers as f32;
        paint.text(
            Pos2::new(x, rect.top() + 8.),
            Align2::CENTER_TOP,
            format!("LAYER {}", layer + 1),
            FontId::proportional(11.),
            CERAMIC,
        );
        if layer > 0 {
            let x = rect.left() + width * layer as f32 / g.layers as f32;
            paint.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(1., LAVENDER.gamma_multiply(0.3)),
            );
        }
    }
    let mut dropped = None;
    let socket = |center: Pos2| center + Vec2::new(size.x * 0.5 - 9., size.y * 0.5);
    if let Some((start, pointer)) = st
        .cable_start
        .and_then(|id| find(g, id))
        .zip(ui.input(|i| i.pointer.latest_pos()))
    {
        paint.line_segment([socket(at(start)), pointer], Stroke::new(2., MINT));
    }
    for (idx, r) in g.routes.iter().enumerate() {
        if let (Some(src), Some(dst)) = (find(g, r.from), find(g, r.to)) {
            let a = socket(at(src));
            let b = at(dst);
            let lift = rect.top() + 35. + (idx % 5) as f32 * 7.;
            let color = match r.kind {
                RouteKind::Audio => MINT,
                RouteKind::Mod => LAVENDER,
                RouteKind::Excite => AMBER,
            };
            paint.add(egui::Shape::line(
                vec![
                    a,
                    Pos2::new(a.x, lift),
                    Pos2::new(b.x - 7., lift),
                    Pos2::new(b.x - 7., b.y - size.y / 2.),
                ],
                Stroke::new(2., color),
            ));
            paint.circle_filled(Pos2::new(b.x - 7., b.y - size.y / 2.), 3., color);
        }
    }
    for id in 0..count {
        let idx = g.slots.iter().position(|s| s.id == id);
        let center = idx.map(|i| at(&g.slots[i])).unwrap_or_else(|| base(id));
        let r = Rect::from_center_size(center, size);
        let resp = ui.interact(r, ui.id().with(("node", id)), Sense::click_and_drag());
        if resp.drag_started() && idx.is_some() {
            st.drag = Some((
                id,
                center,
                ui.input(|i| i.pointer.press_origin()).unwrap_or(center),
            ));
            st.selected = id;
        }
        let center = if let Some((_, start, origin)) = st.drag.filter(|(i, _, _)| *i == id) {
            let pointer = ui.input(|i| i.pointer.latest_pos()).unwrap_or(origin);
            let proposed = start + (pointer - origin);
            Pos2::new(
                proposed
                    .x
                    .clamp(rect.left() + half.x, rect.right() - half.x),
                proposed
                    .y
                    .clamp(rect.top() + half.y, rect.bottom() - half.y),
            )
        } else {
            center
        };
        let r = Rect::from_center_size(center, size);
        if resp.drag_stopped() {
            if let Some(i) = idx {
                let drop = center;
                g.slots[i].x =
                    Some(((drop.x - rect.left() - half.x) / travel.x).clamp(0., 1.) as f64);
                g.slots[i].y =
                    Some(((drop.y - rect.top() - half.y) / travel.y).clamp(0., 1.) as f64);
                changed = true;
            }
            st.drag = None;
        }
        if resp.clicked() {
            st.selected = id;
            st.inspector = 0;
            st.message.clear();
        }
        let fill = if idx.is_some() {
            CERAMIC
        } else {
            Color32::from_rgb(72, 60, 82)
        };
        let ink = if idx.is_some() { INK } else { CERAMIC };
        paint.rect_filled(r, 6., fill);
        if st.selected == id {
            paint.rect_stroke(r, 6., Stroke::new(3., MINT), egui::StrokeKind::Inside);
        }
        paint.text(
            r.center() - Vec2::new(0., 10.),
            Align2::CENTER_CENTER,
            format!(
                "{} · {}",
                id / 2 + 1,
                if id % 2 == 0 { "LEFT" } else { "RIGHT" }
            ),
            FontId::proportional(10.),
            ink,
        );
        if idx.is_some() {
            let out = socket(center);
            paint.circle_filled(out, 5., MINT);
            paint.circle_stroke(out, 5., Stroke::new(1.5, INK));
            let jack = ui
                .interact(
                    Rect::from_center_size(out, Vec2::splat(17.)),
                    ui.id().with(("out", id)),
                    Sense::drag(),
                )
                .on_hover_text("Output jack · drag to a destination");
            if jack.drag_started() {
                st.cable_start = Some(id);
            }
            if jack.drag_stopped() && st.cable_start == Some(id) {
                if let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) {
                    dropped = g
                        .slots
                        .iter()
                        .find(|s| Rect::from_center_size(at(s), size).contains(pointer))
                        .map(|s| (id, s.id));
                }
                st.cable_start = None;
            }
            let peak = mix
                .and_then(|m| {
                    m.a.iter()
                        .position(|v| *v == id as f64)
                        .and_then(|i| m.b.get(i))
                })
                .copied()
                .unwrap_or(0.)
                .clamp(0., 1.) as f32;
            let m0 = Pos2::new(r.left() + 7., r.bottom() - 5.);
            paint.line_segment(
                [m0, m0 + Vec2::new((r.width() - 24.) * peak.sqrt(), 0.)],
                Stroke::new(2., INK),
            );
        }
        let label = idx.map(|i| NAMES[g.slots[i].engine]).unwrap_or("+ Engine");
        paint.text(
            r.center() + Vec2::new(0., 8.),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(if count >= 6 { 10. } else { 13. }),
            ink,
        );
    }
    if let Some((from, to)) = dropped {
        st.selected = from;
        st.dest = g.slots.iter().position(|s| s.id == to).unwrap();
        st.inspector = 1;
        let mut patch = g.clone();
        let route = Route {
            from,
            to,
            kind: RouteKind::Audio,
            param: 0,
            amount: 1.,
            source: Signal::Mix,
            feedback: st.feedback,
        };
        if !patch.routes.contains(&route) {
            patch.routes.push(route);
            match patch.validate() {
                Ok(()) => {
                    g.routes = patch.routes;
                    st.message.clear();
                    changed = true;
                }
                Err(err) => {
                    st.message = err;
                }
            }
        }
    }
    changed
}

fn engine_inspector(
    ui: &mut egui::Ui,
    st: &mut State,
    g: &mut GraphPatch,
    c: &Controls,
    setter: Option<&ParamSetter>,
    eng: &mut engine_ui::State,
    bus: &Option<Arc<worker::Bus>>,
) -> bool {
    let id = st.selected;
    let mut changed = false;
    let current = find(g, id).map(|s| s.engine);
    let mut picked = current;
    ui.horizontal(|ui| {
        ui.heading(format!(
            "Layer {} · {}",
            id / 2 + 1,
            if id % 2 == 0 { "Left" } else { "Right" }
        ));
        egui::ComboBox::from_id_salt(("engine", id))
            .selected_text(current.map_or("Choose an engine", |i| NAMES[i]))
            .show_ui(ui, |ui| {
                for (i, name) in NAMES.iter().enumerate() {
                    ui.selectable_value(&mut picked, Some(i), *name);
                }
            });
        if id != 0 && current.is_some() && ui.button("Remove").clicked() {
            picked = None;
        }
    });
    if picked != current {
        let location = find(g, id).map(|s| (s.x, s.y));
        g.slots.retain(|s| s.id != id);
        g.routes.retain(|r| r.from != id && r.to != id);
        for f in &mut g.faces {
            f.targets.retain(|m| m.slot != id);
        }
        g.faces.retain(|f| !f.targets.is_empty());
        if let Some(e) = picked {
            let mut s = Slot::new(id, e);
            if let Some((x, y)) = location {
                s.x = x;
                s.y = y;
            }
            if id == 0 {
                g.faces.clear();
            }
            g.slots.push(s);
            g.slots.sort_by_key(|s| s.id);
        }
        if id == 0 {
            if let Err(err) = apply(c, setter, eng, g.clone()) {
                st.message = err;
            }
        }
        changed = true;
    }
    let Some(slot) = g.slots.iter_mut().find(|s| s.id == id) else {
        return changed;
    };
    let e = Engine::from_index(slot.engine);
    ui.horizontal(|ui| {
        changed |= ui.checkbox(&mut slot.output, "Mix to output").changed();
        changed |= ui
            .add(egui::Slider::new(&mut slot.gain, 0.0..=2.0).text("Gain"))
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut slot.pan, -1.0..=1.0).text("Pan"))
            .changed();

    });
    ui.horizontal_wrapped(|ui| {
        let reset_name = match e {
            Engine::Learning => "Rebirth / sine",
            Engine::Loom => "Reset thread",
            Engine::Prism | Engine::Garden => "Clear memory",
            Engine::Piano | Engine::Contact | Engine::Omni => "Panic",
            _ => "Reset",
        };
        let reset = ui.button(reset_name).clicked();
        let mut command = reset.then_some(Action::Reset);
        if reset {
            if e == Engine::Learning {
                for (i, spec) in graph::specs(slot.engine).iter().enumerate() {
                    if i != 12 {
                        slot.params[i] = spec.default;
                    }
                }
                changed = true;
            } else if e == Engine::Contact {
                slot.params[12] = 0.;
                changed = true;
            }
        }
        for (label, action) in engine_ui::controls_for(e) {
            if matches!(action,Action::Trigger(_)|Action::Quiet){continue;}
            if ui.button(*label).clicked() {
                if e == Engine::Loom && matches!(action, Action::Measure(0)) {
                    slot.params[17] = 1.;
                    changed = true;
                }
                if e == Engine::Learning && matches!(action, Action::NewSeed) {
                    slot.params[15] = 0.;
                    if slot.params[3] < 0.12 {
                        slot.params[3] = 0.55;
                    }
                    changed = true;
                }
                command = Some(*action);
            }
        }
        if let (Some(b), Some(a)) = (bus, command) {

            let _ = b.commands.push(worker::Command::Slot(id, a));
        }
    });
    if e == Engine::Kick {
        ui.horizontal_wrapped(|ui| {
            for (i, beat) in slot.rhythm.iter_mut().enumerate() {
                if ui
                    .add(egui::Button::new(format!("{}", i + 1)).selected(*beat != 0))
                    .on_hover_text(["Rest", "Hit", "Accent"][*beat as usize])
                    .clicked()
                {
                    *beat = (*beat + 1) % 3;
                    changed = true;
                }
            }
        });
    }
    egui::ComboBox::from_id_salt(("node-preset", id))
        .selected_text("Engine presets")
        .show_ui(ui, |ui| {
            let presets = crate::factory::presets(e);
            if ui.button("Initial settings").clicked() {
                slot.params = Slot::new(id, slot.engine).params;
                changed = true;
            }
            for (name, values) in presets {
                if ui.button(name).clicked() {
                    if (e as usize) < 9 {
                        slot.params = Slot::new(id, slot.engine).params;
                    }
                    for (i, v) in values {
                        if let Some(p) = slot.params.get_mut(i) {
                            *p = v;
                        }
                    }
                    if let Some(b) = bus {
                        let action = match e {
                            Engine::Ember => Some(Action::NewSeed),
                            Engine::Garden | Engine::Prism | Engine::Loom => {
                                Some(Action::Trigger(1.))
                            }
                            _ if (e as usize) < Engine::Omni as usize => Some(Action::Reset),
                            _ => None,
                        };
                        if let Some(a) = action {
                            let _ = b.commands.push(worker::Command::Slot(id, a));
                        }
                    }
                    changed = true;
                }
            }
        });
    let preset_changed = changed;
    let specs = graph::specs(slot.engine);
    egui::Grid::new(("node-params", id))
        .num_columns(2)
        .show(ui, |ui| {
            for (i, s) in specs.iter().enumerate() {
                ui.label(s.label);
                let v = &mut slot.params[i];
                let before = *v;
                if s.choices.is_empty() {
                    ui.add(
                        egui::Slider::new(v, s.lo..=s.hi)
                            .logarithmic(s.log)
                            .max_decimals(4),
                    );
                } else {
                    let curr = (*v - s.lo).round() as usize;
                    egui::ComboBox::from_id_salt(("nodechoice", id, i))
                        .selected_text(s.choices.get(curr).unwrap_or(&"?").to_string())
                        .show_ui(ui, |ui| {
                            for (n, label) in s.choices.iter().enumerate() {
                                ui.selectable_value(v, s.lo + n as f64, *label);
                            }
                        });
                }
                if *v != before || preset_changed {
                    if id == 0 && !g.faces.iter().any(|f| f.index == i) {
                        if let Some(setter) = setter {
                            board_store::set_host_face(
                                c,
                                e,
                                i,
                                graph::normalize(slot.engine, i, *v),
                                setter,
                            );
                        } else {
                            eng.values[i] = Some(*v as f32);
                        }
                    }
                    if *v != before {
                        changed = true;
                    }
                }
                ui.end_row();
            }
        });
    changed
}

fn selector(ui: &mut egui::Ui, id: &str, value: &mut usize, labels: &[String]) {
    if labels.is_empty() {
        return;
    }
    *value = (*value).min(labels.len() - 1);
    egui::ComboBox::from_id_salt(id)
        .selected_text(&labels[*value])
        .show_ui(ui, |ui| {
            for (i, l) in labels.iter().enumerate() {
                ui.selectable_value(value, i, l);
            }
        });
}
fn cables(ui: &mut egui::Ui, st: &mut State, g: &mut GraphPatch) -> bool {
    let mut changed = false;
    let mut remove = None;
    for (i, r) in g.routes.iter_mut().enumerate() {
        let from = g.slots.iter().find(|s| s.id == r.from).unwrap();
        let to = g.slots.iter().find(|s| s.id == r.to).unwrap();
        let label = match r.kind {
            RouteKind::Mod => graph::specs(to.engine)[r.param].label.to_string(),
            RouteKind::Audio => "Mix input".into(),
            RouteKind::Excite => format!("Excitation {}", r.param + 1),
        };
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} / {}  →  {} / {}{}",
                title(from),
                signal_label(&r.source),
                title(to),
                label,
                if r.feedback { " (feedback)" } else { "" }
            ));
            changed |= ui
                .add(egui::Slider::new(&mut r.amount, -1.0..=1.0).text("Amount"))
                .changed();
            if ui.button("Disconnect").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        g.routes.remove(i);
        changed = true;
    }
    let Some(src) = find(g, st.selected) else {
        ui.label("Choose an engine to connect.");
        return changed;
    };
    ui.label(format!("Connect from {}", title(src)));
    let (source_id, source_engine) = (src.id, src.engine);
    let options: Vec<_> = g.slots.iter().map(title).collect();
    ui.horizontal_wrapped(|ui| {
        selector(
            ui,
            "route kind",
            &mut st.route_type,
            &["Audio mix".into(), "Modulation".into(), "Excitation".into()],
        );
        let sigs = signals(source_engine, st.route_type);
        selector(
            ui,
            "signal",
            &mut st.signal,
            &sigs
                .iter()
                .map(|s| signal_label(s).to_string())
                .collect::<Vec<_>>(),
        );
        selector(ui, "destination", &mut st.dest, &options);
    });
    let dst = &g.slots[st.dest.min(g.slots.len() - 1)];
    let dest_id = dst.id;
    if st.route_type == 1 {
        selector(
            ui,
            "target parameter",
            &mut st.target,
            &graph::specs(dst.engine)
                .iter()
                .map(|s| s.label.to_string())
                .collect::<Vec<_>>(),
        );
    } else if st.route_type == 2 {
        selector(
            ui,
            "excitation",
            &mut st.target,
            &(1..=6)
                .map(|v| format!("Excitation {v}"))
                .collect::<Vec<_>>(),
        );
    }
    ui.horizontal(|ui| {
        let amount = st.amount.get_or_insert(0.5);
        ui.add(egui::Slider::new(amount, -1.0..=1.0).text("Amount"));
        ui.checkbox(&mut st.feedback, "Delayed feedback");
        if ui.button("Connect").clicked() {
            let mut next = g.clone();
            let available = signals(source_engine, st.route_type);
            next.routes.push(Route {
                from: source_id,
                to: dest_id,
                kind: match st.route_type {
                    0 => RouteKind::Audio,
                    1 => RouteKind::Mod,
                    _ => RouteKind::Excite,
                },
                source: available[st.signal.min(available.len() - 1)].clone(),
                param: if st.route_type == 0 { 0 } else { st.target },
                amount: *amount,
                feedback: st.feedback,
            });
            match next.validate() {
                Ok(()) => {
                    g.routes = next.routes;
                    changed = true;
                    st.message.clear();
                }
                Err(err) => st.message = err,
            }
        }
    });
    changed
}

fn face_value(g: &GraphPatch, c: &Controls, setter: Option<&ParamSetter>, index: usize) -> f64 {
    let slot = front(g);
    if setter.is_some() {
        board_store::host_face(c, Engine::from_index(slot.engine), index)
    } else {
        board_store::captured_value(g, slot, index)
    }
}
fn mappings(
    ui: &mut egui::Ui,
    st: &mut State,
    g: &mut GraphPatch,
    c: &Controls,
    setter: Option<&ParamSetter>,
) -> bool {
    let mut changed = false;
    let front_engine = front(g).engine;
    let specs = graph::specs(front_engine);
    let labels = specs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            g.faces
                .iter()
                .find(|f| f.index == i)
                .map_or_else(|| s.label.to_owned(), |f| f.name.clone())
        })
        .collect::<Vec<_>>();
    selector(ui, "face knob", &mut st.face, &labels);
    let value = face_value(g, c, setter, st.face);
    let explicit = g.faces.iter().position(|f| f.index == st.face);
    let mut clear = false;
    if let Some(i) = explicit {
        let f = &mut g.faces[i];
        let mut remove = None;
        ui.horizontal(|ui| {
            ui.label("Knob label");
            changed |= ui.text_edit_singleline(&mut f.name).changed();
            if ui.button("Restore original mapping").clicked() {
                clear = true;
            }
        });
        for (n, t) in f.targets.iter_mut().enumerate() {
            let slot = g.slots.iter().find(|s| s.id == t.slot).unwrap();
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} / {}",
                    title(slot),
                    graph::specs(slot.engine)[t.param].label
                ));
                changed |= ui
                    .add(egui::Slider::new(&mut t.min, 0.0..=1.0).text("From"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut t.max, 0.0..=1.0).text("To"))
                    .changed();
                if ui.button("Remove mapping").clicked() {
                    remove = Some(n);
                }
            });
        }
        if let Some(n) = remove {
            f.targets.remove(n);
            changed = true;
            if f.targets.is_empty() {
                clear = true;
            }
        }
    } else {
        ui.label(format!(
            "{} controls its original {} parameter.",
            labels[st.face], NAMES[front_engine]
        ));
    }
    if clear {
        g.faces.retain(|f| f.index != st.face);
        return true;
    }
    ui.horizontal_wrapped(|ui| {
        selector(
            ui,
            "mapped slot",
            &mut st.dest,
            &g.slots.iter().map(title).collect::<Vec<_>>(),
        );
        let dest = &g.slots[st.dest];
        selector(
            ui,
            "mapped param",
            &mut st.target,
            &graph::specs(dest.engine)
                .iter()
                .map(|p| p.label.to_string())
                .collect::<Vec<_>>(),
        );
        if ui.button("Map knob").clicked() {
            let mut next = g.clone();
            let f = if let Some(i) = explicit {
                &mut next.faces[i]
            } else {
                next.faces.push(Face {
                    index: st.face,
                    name: labels[st.face].clone(),
                    value,
                    targets: Vec::new(),
                });
                next.faces.last_mut().unwrap()
            };
            f.targets.push(Mapping {
                slot: dest.id,
                param: st.target,
                min: 0.,
                max: 1.,
            });
            match next.validate() {
                Ok(()) => {
                    g.faces = next.faces;
                    changed = true;
                    st.message.clear();
                }
                Err(err) => st.message = err,
            }
        }
    });
    changed
}

fn draw_front(ui: &mut egui::Ui, bus: &worker::Bus, e: Engine, running: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 132.), Sense::hover());
    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, 8., INK);
    let Ok(v) = bus.view.try_lock() else { return };
    if v.0 != e {
        return;
    }
    if e == Engine::Memory {
        let mut points = Vec::new();
        for (i, displacement) in v.1.a.iter().take(6).enumerate() {
            let center = Pos2::new(
                rect.left() + (i as f32 + 0.5) * rect.width() / 6.,
                rect.center().y,
            );
            let point = center
                - Vec2::new(
                    0.,
                    (*displacement as f32).clamp(-1., 1.) * rect.height() * 0.4,
                );
            points.push(point);
            paint.circle_filled(point, 8., LAVENDER);
        }
        if !points.is_empty() {
            paint.add(egui::Shape::line(points, Stroke::new(2., MINT)));
        }
    } else if (e as usize) < Engine::Omni as usize {
        if let Ok(m) = bus.mix.try_lock() {
            let points: Vec<_> = m
                .scope
                .iter()
                .enumerate()
                .map(|(i, &amp)| {
                    Pos2::new(
                        rect.left() + i as f32 / (m.scope.len() - 1).max(1) as f32 * rect.width(),
                        rect.center().y - amp.clamp(-1., 1.) * rect.height() * 0.48,
                    )
                })
                .collect();
            if points.len() > 1 {
                paint.add(egui::Shape::line(points, Stroke::new(1.7, MINT)));
            }
        }
    } else {
        engine_ui::engine_visuals::draw(&paint, rect, e, &v.1, running);
    }
}
fn faceplate(
    ui: &mut egui::Ui,
    st: &mut State,
    g: &mut GraphPatch,
    c: &Controls,
    setter: Option<&ParamSetter>,
) -> bool {
    let mut changed = false;
    let e = front(g).engine;
    let specs = graph::specs(e);
    if st.face_engine != Some(e) {st.face_engine=Some(e);st.face_drag=[0.;24];st.face_wheel=[0.;24];}
    if st.knob.is_none() {
        let bmp = image::load_from_memory(include_bytes!(
            "../../../iOS/Assets.xcassets/CeramicKnob.imageset/knob.png"
        ))
        .expect("bundled knob")
        .into_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied(
            [bmp.width() as usize, bmp.height() as usize],
            bmp.as_raw(),
        );
        st.knob = Some(ui.ctx().load_texture(
            "Hyacinth ceramic knob",
            pixels,
            egui::TextureOptions::LINEAR,
        ));
    }
    let columns = ((ui.available_width() / 125.) as usize).clamp(2, 6);
    egui::Grid::new("faceplate knobs")
        .num_columns(columns).spacing([12., 8.])
        .show(ui, |ui| {
            for (i, s) in specs.iter().enumerate() {
                let f = g.faces.iter().position(|f| f.index == i);
                let label = f.map_or(s.label, |k| g.faces[k].name.as_str()).to_owned();
                let mut norm = face_value(g, c, setter, i);
                let normalized = norm;
                let mut dragging = false;
                let mut stopping = false;
                ui.vertical_centered(|ui| {
                    ui.set_width(111.);
                    ui.label(egui::RichText::new(label).strong());
                    let (rect, response) = ui.allocate_exact_size(Vec2::splat(41.), Sense::click_and_drag());
                    let response = response.on_hover_text("Drag up or right to increase. Hold Shift for fine movement. Double-click for the original value. Scroll to adjust.");
                    if response.drag_started() {
                        st.face_drag[i]=norm as f32;st.face_wheel[i]=0.;
                        if let Some(setter)=setter {board_store::host_face_gesture(c,Engine::from_index(e),i,setter,true);}
                    }
                    dragging=response.dragged();stopping=response.drag_stopped();
                    if dragging {
                        let (delta,fine)=ui.input(|i|(i.pointer.delta(),i.modifiers.shift));
                        st.face_drag[i]=crate::knob_interaction::advance(st.face_drag[i],delta,1.,fine);
                        norm=st.face_drag[i] as f64;
                    }
                    if response.double_clicked() { norm=graph::normalize(e,i,s.default); }
                    if response.hovered() && !dragging {
                        let scroll=ui.input(|i|i.smooth_scroll_delta.y);
                        if scroll!=0. {norm=crate::knob_interaction::wheel(norm as f32,scroll,if s.choices.len()>1{Some(s.choices.len()-1)}else{None},&mut st.face_wheel[i]) as f64;}
                    }
                    let painter=ui.painter();
                    painter.image(st.knob.as_ref().unwrap().id(),rect,Rect::from_min_max(Pos2::ZERO, Pos2::new(1.,1.)),Color32::WHITE);
                    let direction=Vec2::angled(std::f32::consts::PI * (0.75 + 1.5 * norm as f32));
                    painter.line_segment([rect.center()+direction*5.,rect.center()+direction*14.],Stroke::new(2.,INK));
                    let actual=graph::denormalize(e,i,norm);
                    if s.choices.is_empty() {
                        let mut edited = actual;
                        if ui.add(egui::DragValue::new(&mut edited).speed((s.hi-s.lo)*0.002).range(s.lo..=s.hi).max_decimals(4)).changed() {
                            norm = graph::normalize(e,i,edited);
                        }
                    } else {
                        egui::ComboBox::from_id_salt(("face choice",i))
                            .selected_text(*s.choices.get((actual-s.lo).round() as usize).unwrap_or(&""))
                            .show_ui(ui, |ui|for (n,choice) in s.choices.iter().enumerate(){
                                ui.selectable_value(&mut norm,graph::normalize(e,i,s.lo+n as f64),*choice);
                            });
                    }
                });
                if normalized != norm {
                    if let Some(setter) = setter {
                        board_store::set_host_face_during_gesture(c, Engine::from_index(e), i, norm, setter, dragging || stopping);
                    }
                    if let Some(ix) = f {g.faces[ix].value=norm;} else {
                        g.slots.iter_mut().find(|s| s.id == 0).unwrap().params[i]=graph::denormalize(e,i,norm);
                    }
                    changed=true;
                }
                if stopping {if let Some(setter)=setter {board_store::host_face_gesture(c,Engine::from_index(e),i,setter,false);}}
                if (i+1)%columns==0 {ui.end_row();}
            }
        });
    changed
}

fn library(
    ui: &mut egui::Ui,
    st: &mut State,
    g: &mut GraphPatch,
    c: &Controls,
    setter: Option<&ParamSetter>,
    eng: &mut engine_ui::State,
) {
    ui.horizontal(|ui| {
        ui.label("Patch name");
        if ui.text_edit_singleline(&mut st.name).changed() {
            st.overwrite = false;
        }
        if ui
            .button(if st.overwrite {
                "Replace saved patch"
            } else {
                "Save patch"
            })
            .clicked()
        {
            let mut save = g.clone();
            save.name = st.name.trim().to_string();
            let front = front(&save).engine;
            if setter.is_some() {
                for index in 0..graph::specs(front).len() {
                    let norm = board_store::host_face(c, Engine::from_index(front), index);
                    if let Some(face) = save.faces.iter_mut().find(|f| f.index == index) {
                        face.value = norm;
                    } else {
                        save.slots.iter_mut().find(|s| s.id == 0).unwrap().params[index] =
                            graph::denormalize(front, index, norm);
                    }
                }
            }
            match patch_library::save(&save.name, &save, st.overwrite) {
                Ok(()) => {
                    let _ = c.board.replace(Some(save.clone()));
                    *g = save;
                    st.message = format!("Saved {}", g.name);
                    st.overwrite = false;
                    st.saved = patch_library::list().unwrap_or_default();
                }
                Err(err) => {
                    st.overwrite = err.kind() == std::io::ErrorKind::AlreadyExists;
                    st.message = if st.overwrite {
                        "This name exists. Choose Replace saved patch to update it.".into()
                    } else {
                        err.to_string()
                    };
                }
            }
        }
    });
    let mut chosen = None;
    egui::ComboBox::from_id_salt("factory boards")
        .selected_text("Factory patches")
        .show_ui(ui, |ui| {
            for g in graph::factory_graphs() {
                if ui.button(&g.name).clicked() {
                    chosen = Some(g);
                }
            }
        });
    egui::ComboBox::from_id_salt("saved boards")
        .selected_text("Saved patches")
        .show_ui(ui, |ui| {
            if st.saved.is_empty() {
                ui.label("No saved patches");
            }
            for name in &st.saved {
                if ui.button(name).clicked() {
                    match patch_library::load::<GraphPatch>(name) {
                        Ok(g) => chosen = Some(g),
                        Err(err) => st.message = err.to_string(),
                    }
                }
            }
        });
    if let Some(mut chosen) = chosen {
        if let Err(err) = board_store::complete_params(&mut chosen) {
            st.message = err;
            return;
        }
        match apply(c, setter, eng, chosen.clone()) {
            Ok(()) => {
                *g = chosen;
                st.name = g.name.clone();
                st.selected = 0;
                st.message.clear();
                st.overwrite = false;
            }
            Err(err) => st.message = err,
        }
    }
}
fn keyboard(
    ui: &mut egui::Ui,
    st: &mut State,
    eng: &mut engine_ui::State,
    c: &Controls,
    setter: Option<&ParamSetter>,
    bus: Option<&worker::Bus>,
) {
    ui.separator();
    ui.horizontal(|ui| {
        let octave = st.octave.get_or_insert(3);
        if ui.button("−").clicked() {
            *octave = octave.saturating_sub(1).max(1);
        }
        if ui.button("+").clicked() {
            *octave = (*octave + 1).min(6);
        }
        ui.label(format!("C{}", *octave));
        for (i, n) in [
            "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B", "C",
        ]
        .iter()
        .enumerate()
        {
            let pitch = 12 * (*octave + 1) + i as u8;
            let response = ui.add(egui::Button::new(*n).selected(st.note == Some(pitch)));
            if response.is_pointer_button_down_on() && st.note != Some(pitch) {
    
                if let Some(b) = bus {
                    if let Some(old) = st.note {
                        let _ = b
                            .commands
                            .push(worker::Command::TimedBoard(Action::Note(old, false, 0.), 0));
                    }
                    let _ = b.commands.push(worker::Command::TimedBoard(
                        Action::Note(pitch, true, 0.8),
                        0,
                    ));
                }
                st.note = Some(pitch);
            }
        }
    });
    if !ui.input(|i| i.pointer.primary_down()) {
        if let (Some(note), Some(b)) = (st.note.take(), bus) {
            let _ = b.commands.push(worker::Command::TimedBoard(
                Action::Note(note, false, 0.),
                0,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_layouts_render_all_factory_boards_and_engine_faceplates() {
        let ctx = egui::Context::default();
        let controls = Controls::default();
        let mut state = State::default();
        let mut engine = engine_ui::State::default();
        let mut graphs = graph::factory_graphs();
        graphs.extend(
            (0..NAMES.len())
                .map(|e| board_store::from_current(&controls, Engine::from_index(e), None)),
        );
        for mut graph in graphs {
            for tab in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                    ..Default::default()
                };
                let frame = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| match tab {
                        0 => {
                            board(ui, &mut state, &mut graph, None);
                            engine_inspector(
                                ui,
                                &mut state,
                                &mut graph,
                                &controls,
                                None,
                                &mut engine,
                                &None,
                            );
                        }
                        1 => {
                            cables(ui, &mut state, &mut graph);
                        }
                        2 => {
                            mappings(ui, &mut state, &mut graph, &controls, None);
                        }
                        _ => {
                            faceplate(ui, &mut state, &mut graph, &controls, None);
                        }
                    });
                });
                assert!(!frame.shapes.is_empty());
                graph.validate().unwrap();
            }
        }
    }
    #[test]
    fn node_drag_and_output_jack_gestures_edit_the_persisted_graph() {
        let ctx = egui::Context::default();
        let mut st = State::default();
        let mut graph = graph::factory_graphs().remove(0);
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut frame = |events: Vec<egui::Event>, g: &mut GraphPatch| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1100., 760.))),
                events,
                ..Default::default()
            };
            let display = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    board(ui, &mut st, g, None);
                });
            });
            display
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Rect(s)
                        if s.fill == INK && (s.rect.height() - 220.).abs() < 0.01 =>
                    {
                        Some(s.rect)
                    }
                    _ => None,
                })
                .expect("drawn board bounds")
        };
        let board = frame(vec![], &mut graph);
        let left = Pos2::new(board.left() + board.width() * 0.25, board.center().y);
        let right = Pos2::new(board.left() + board.width() * 0.75, board.center().y);
        let end = left + Vec2::new(73., -47.);
        frame(vec![egui::Event::PointerMoved(left)], &mut graph);
        frame(vec![pointer(left, true)], &mut graph);
        frame(vec![egui::Event::PointerMoved(end)], &mut graph);
        frame(vec![pointer(end, false)], &mut graph);
        let s = front(&graph);
        assert!(
            s.x.is_some() && s.y.is_some(),
            "node movement must persist after release"
        );
        // Desktop nodes have a 150 × 54 point maximum footprint. The output jack is at the lower-right.
        let out = end + Vec2::new(66., 27.);
        frame(vec![egui::Event::PointerMoved(out)], &mut graph);
        frame(vec![pointer(out, true)], &mut graph);
        frame(vec![egui::Event::PointerMoved(right)], &mut graph);
        frame(vec![pointer(right, false)], &mut graph);
        assert_eq!(
            graph.routes.len(),
            1,
            "dragging a jack should connect the two slots"
        );
        assert_eq!((graph.routes[0].from, graph.routes[0].to), (0, 1));
        graph.validate().unwrap();
    }
}
