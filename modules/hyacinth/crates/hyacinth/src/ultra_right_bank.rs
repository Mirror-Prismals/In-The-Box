use super::{choices, toggle, Destination, ACCENT};
use crate::{
    knob_interaction::{self, KnobState},
    ui::{draw_knob_pointer, ultra_ceramic_knob},
    ultra_controls::{
        HyacinthUltraControls, FILTER_LABELS, FILTER_TARGET_START, LFO_RATE_TARGET_START,
        LFO_SHAPES,
    },
    ultra_mod_drag::Routing,
};
use egui_baseview::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use nih_plug::prelude::*;

const DISPLAY: Color32 = Color32::from_rgb(24, 19, 32);
const GRID: Color32 = Color32::from_rgb(54, 43, 69);
const TEXT: Color32 = Color32::from_rgb(226, 215, 239);
const DIM: Color32 = Color32::from_rgb(170, 155, 185);
const FILTER_ORDER: [&str; 3] = ["Parallel", "A → B", "B → A"];
const ENVELOPES: [&str; 4] = ["Env 1", "Env 2", "Env 3", "Env 4"];
const LFOS: [&str; 4] = ["LFO 1", "LFO 2", "LFO 3", "LFO 4"];
const FILTERS: [&str; 2] = ["Filter A", "Filter B"];

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Section {
    #[default]
    Envelopes,
    Lfos,
    Filters,
}

#[derive(Default)]
pub(super) struct RightBank {
    section: Section,
    envelope: usize,
    lfo: usize,
    filter: usize,
}

impl RightBank {
    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        controls: &HyacinthUltraControls,
        setter: Option<&ParamSetter<'_>>,
        routing: &Routing<'_>,
    ) {
        ui.spacing_mut().item_spacing = Vec2::new(9., 6.);
        ui.horizontal(|ui| {
            for (section, title) in [
                (Section::Envelopes, "Envelopes"),
                (Section::Lfos, "LFOs"),
                (Section::Filters, "Filters"),
            ] {
                ui.selectable_value(&mut self.section, section, title);
            }
        });
        ui.add_space(6.);
        if select_source(
            ui,
            &mut self.envelope,
            &ENVELOPES,
            self.section == Section::Envelopes,
            routing,
            1,
        ) {
            self.section = Section::Envelopes;
        }
        if select_source(
            ui,
            &mut self.lfo,
            &LFOS,
            self.section == Section::Lfos,
            routing,
            5,
        ) {
            self.section = Section::Lfos;
        }
        match self.section {
            Section::Envelopes => {
                let env = &controls.envelopes[self.envelope];
                envelope_plot(
                    ui,
                    env.attack.value(),
                    env.decay.value(),
                    env.sustain.value(),
                    env.release.value(),
                );
                knobs(ui, [(&env.attack, "Attack"), (&env.decay, "Decay")], setter);
                knobs(
                    ui,
                    [(&env.sustain, "Sustain"), (&env.release, "Release")],
                    setter,
                );
            }
            Section::Lfos => {
                let lfo = &controls.lfos[self.lfo];
                choices(ui, "Waveform", &lfo.shape, &LFO_SHAPES, setter, 148.);
                lfo_plot(ui, lfo.shape.value());
                ui.columns(2, |columns| {
                    let (rate, title) = if lfo.sync.value() {
                        (&lfo.beats, "Beats per cycle")
                    } else {
                        (&lfo.hz, "Rate")
                    };
                    let response = rotary(&mut columns[0], rate, title, setter);
                    routing.knob_destination(
                        &columns[0],
                        &response,
                        Destination::Rack(LFO_RATE_TARGET_START + self.lfo),
                    );
                    columns[1].add_space(22.);
                    toggle(&mut columns[1], "Tempo sync", &lfo.sync, setter);
                    toggle(&mut columns[1], "Retrigger on note", &lfo.retrigger, setter);
                });
            }
            Section::Filters => {
                ui.horizontal(|ui| {
                    for (index, title) in FILTERS.iter().enumerate() {
                        ui.selectable_value(&mut self.filter, index, *title);
                    }
                    toggle(
                        ui,
                        "Enabled",
                        &controls.filters[self.filter].enabled,
                        setter,
                    );
                });
                let filter = &controls.filters[self.filter];
                filter_plot(
                    ui,
                    filter.enabled.value(),
                    filter.kind.value(),
                    filter.cutoff.value(),
                    filter.resonance.value(),
                );
                let responses = knobs(
                    ui,
                    [(&filter.cutoff, "Cutoff"), (&filter.resonance, "Resonance")],
                    setter,
                );
                for (index, response) in responses.iter().enumerate() {
                    routing.knob_destination(
                        ui,
                        response,
                        Destination::Rack(FILTER_TARGET_START + self.filter * 2 + index),
                    );
                }
                choices(ui, "Type", &filter.kind, &FILTER_LABELS, setter, 150.);
                choices(
                    ui,
                    "Routing",
                    &controls.filter_order,
                    &FILTER_ORDER,
                    setter,
                    150.,
                );
            }
        }
    }
}

fn select_source(
    ui: &mut egui::Ui,
    selected: &mut usize,
    labels: &[&str],
    active: bool,
    routing: &Routing<'_>,
    first_source: usize,
) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        let mut clicked = false;
        for (index, title) in labels.iter().enumerate() {
            if index != 0 {
                ui.add_space(6.);
            }
            if ui
                .selectable_label(active && *selected == index, *title)
                .clicked()
            {
                *selected = index;
                clicked = true;
            }
            routing.source(ui, first_source + index);
        }
        clicked
    })
    .inner
}

fn knobs(
    ui: &mut egui::Ui,
    [(left, left_title), (right, right_title)]: [(&FloatParam, &str); 2],
    setter: Option<&ParamSetter<'_>>,
) -> [egui::Response; 2] {
    ui.columns(2, |columns| {
        [
            rotary(&mut columns[0], left, left_title, setter),
            rotary(&mut columns[1], right, right_title, setter),
        ]
    })
}

fn rotary(
    ui: &mut egui::Ui,
    parameter: &FloatParam,
    title: &str,
    setter: Option<&ParamSetter<'_>>,
) -> egui::Response {
    const DIAMETER: f32 = 124.;
    let scale = DIAMETER / 104.;
    let (cell, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), DIAMETER + 34.),
        Sense::hover(),
    );
    let center = egui::pos2(cell.center().x, cell.top() + DIAMETER / 2.);
    let artwork = Rect::from_center_size(center, Vec2::splat(DIAMETER));
    let id = ui
        .id()
        .with(("modulator-knob", parameter as *const FloatParam as usize));
    let response = ui.interact(
        artwork.shrink(11. * scale),
        id,
        if setter.is_some() {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let mut state = ui
        .ctx()
        .data(|data| data.get_temp::<KnobState>(id))
        .unwrap_or_default();
    let base = parameter.unmodulated_normalized_value();
    let live = parameter.modulated_normalized_value();
    let (value, editing) =
        knob_interaction::update(ui, &response, parameter, &mut state, base, scale, setter);
    ui.ctx().data_mut(|data| data.insert_temp(id, state));

    let painter = ui.painter();
    let texture = ultra_ceramic_knob(ui.ctx());
    painter.image(
        texture.id(),
        artwork,
        Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::WHITE,
    );
    let displayed = draw_knob_pointer(
        painter,
        center,
        scale,
        value,
        ((live - base).abs() > 0.001).then_some(live),
        editing || response.dragged(),
    );
    painter.text(
        egui::pos2(center.x, cell.top() + DIAMETER + 1.),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(13.),
        TEXT,
    );
    painter.text(
        egui::pos2(center.x, cell.top() + DIAMETER + 21.),
        Align2::CENTER_CENTER,
        parameter.normalized_value_to_string(displayed, true),
        FontId::monospace(12.),
        if response.hovered() { ACCENT } else { DIM },
    );
    response.on_hover_text("Drag up or right. Shift for fine control. Double-click to reset.")
}

fn plot(
    ui: &mut egui::Ui,
    baseline: f32,
    points: impl IntoIterator<Item = (f32, f32)>,
) -> egui::Response {
    let (panel, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 100.), Sense::hover());
    let rect = panel.shrink2(Vec2::new(10., 12.));
    let painter = ui.painter_at(panel);
    painter.rect_filled(panel, 6., DISPLAY);
    painter.rect_stroke(panel, 6., Stroke::new(1., GRID), egui::StrokeKind::Inside);
    for step in 0..=8 {
        let x = rect.left() + rect.width() * step as f32 / 8.;
        painter.vline(x, rect.y_range(), Stroke::new(1., GRID));
    }
    for step in 0..=4 {
        let y = rect.top() + rect.height() * step as f32 / 4.;
        painter.hline(rect.x_range(), y, Stroke::new(1., GRID));
    }
    painter.hline(
        rect.x_range(),
        rect.bottom() - rect.height() * baseline,
        Stroke::new(1., DIM.gamma_multiply(0.52)),
    );
    let points = points
        .into_iter()
        .map(|(x, y)| {
            egui::pos2(
                rect.left() + x * rect.width(),
                rect.bottom() - y * rect.height(),
            )
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(2., ACCENT)));
    response
}

fn envelope_plot(ui: &mut egui::Ui, attack: f32, decay: f32, sustain: f32, release: f32) {
    let sustain_length = (0.2 * (attack + decay + release)).max(0.1);
    let sustain_end = attack + decay + sustain_length;
    let length = sustain_end + release;
    plot(
        ui,
        0.,
        [
            (0., 0.),
            (attack / length, 1.),
            ((attack + decay) / length, sustain),
            (sustain_end / length, sustain),
            (1., 0.),
        ],
    )
    .on_hover_text("Attack, decay, sustain while held, and release after the note ends.");
}

fn lfo_plot(ui: &mut egui::Ui, shape: i32) {
    let points = match shape {
        1 => vec![(0., 0.), (0.5, 1.), (1., 0.)],
        2 => vec![(0., 0.), (1., 1.)],
        3 => vec![(0., 1.), (0.5, 1.), (0.5, 0.), (1., 0.)],
        4 => vec![
            (0., 0.68),
            (0.25, 0.68),
            (0.25, 0.3),
            (0.5, 0.3),
            (0.5, 0.81),
            (0.75, 0.81),
            (0.75, 0.44),
            (1., 0.44),
        ],
        _ => (0..=64)
            .map(|step| {
                let x = step as f32 / 64.;
                (x, 0.5 + 0.5 * (x * std::f32::consts::TAU).sin())
            })
            .collect(),
    };
    plot(ui, 0.5, points).on_hover_text("LFO waveform. Sample and hold uses an example pattern.");
}

fn filter_plot(ui: &mut egui::Ui, enabled: bool, kind: i32, cutoff: f32, resonance: f32) {
    let warped = |hz: f32| (std::f32::consts::PI * hz / 48_000.).tan();
    let corner = warped(cutoff);
    let damping = 2. - 1.94 * resonance;
    let gain_height = |db: f32| ((db + 36.) / 62.).clamp(0., 1.);
    let points = (0..=96).map(|step| {
        let x = step as f32 / 96.;
        let ratio = warped(20. * 1000_f32.powf(x)) / corner;
        let gain = if enabled {
            let squared = ratio * ratio;
            let denominator = (1. - squared).hypot(damping * ratio);
            match kind {
                1 => squared / denominator,
                2 => ratio / denominator,
                3 => (1. - squared).abs() / denominator,
                _ => 1. / denominator,
            }
        } else {
            1.
        };
        (x, gain_height(20. * gain.max(1e-6).log10()))
    });
    plot(ui, gain_height(0.), points).on_hover_text(
        "Nominal response from 20 Hz to 20 kHz at 48 kHz. Enable the filter to apply it.",
    );
}
