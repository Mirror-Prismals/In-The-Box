//! Envelope editing uses plain seconds and gain. Host automation remains in
//! the existing parameter ranges, including their original skew.
use super::{routed_knob, text, Routing, BRASS, DIM, INSET, IVORY};
use crate::ultra_params::{EnvelopeControls, ENVELOPE_TARGET_START};
use egui_baseview::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use nih_plug::prelude::{FloatParam, Param, ParamSetter};

const NAMES: [&str; 4] = ["ATTACK", "DECAY", "SUSTAIN", "RELEASE"];
const HANDLES: [&str; 4] = ["A", "D", "S", "R"];
const HELP: [&str; 4] = [
    "Attack · drag horizontally to set the time to peak",
    "Decay · drag horizontally for time, vertically for sustain level",
    "Sustain · drag up for a higher held level",
    "Release · drag horizontally to set the time after note-off",
];

// Use one compressed time scale for all three stages. The minimum span keeps
// even a 1 ms stage selectable. The hold is a visual gap, not a timed stage.
const MIN_SPAN: f32 = 24.;
const HOLD: f32 = 64.;
const MAX_MS: f32 = 30_000.;

fn time_scale(plot: Rect) -> f32 {
    (plot.width() - HOLD - 3. * MIN_SPAN) / (3. * MAX_MS.ln())
}

fn time_span(seconds: f32, scale: f32) -> f32 {
    MIN_SPAN + (seconds * 1000.).ln() * scale
}

fn points(plot: Rect, values: [f32; 4]) -> [Pos2; 4] {
    let scale = time_scale(plot);
    let attack = plot.left() + time_span(values[0], scale);
    let decay = attack + time_span(values[1], scale);
    let sustain = plot.bottom() - values[2] * plot.height();
    let release = decay + HOLD + time_span(values[3], scale);
    [
        Pos2::new(attack, plot.top()),
        Pos2::new(decay, sustain),
        Pos2::new(decay + HOLD / 2., sustain),
        Pos2::new(release, plot.bottom()),
    ]
}

#[derive(Clone, Copy, Default)]
struct Drag {
    origin: Pos2,
    initial: [f32; 4],
    preview: [f32; 4],
    editing: [bool; 4],
}

fn edit_handle(
    ui: &egui::Ui,
    response: &egui::Response,
    handle: usize,
    plot: Rect,
    params: [&FloatParam; 4],
    setter: &ParamSetter,
    values: &mut [f32; 4],
) {
    let id = response.id.with("drag");
    let mut drag = ui.ctx().data_mut(|data| data.remove_temp::<Drag>(id));
    if drag.is_none() && response.is_pointer_button_down_on() {
        let origin = response.interact_pointer_pos().unwrap_or(response.rect.center());
        drag = Some(Drag {
            origin,
            initial: *values,
            preview: *values,
            editing: [false; 4],
        });
    }
    let mut was_editing = false;
    if let Some(mut drag) = drag {
        if let Some(pointer) = response.interact_pointer_pos() {
            let delta = pointer - drag.origin;
            // Egui treats very short moves as clicks. A handle still needs
            // to respond to these, especially at short envelope times.
            let delta = if delta.length() < 1. && !drag.editing.iter().any(|v| *v) {
                Vec2::ZERO
            } else {
                delta
            };
            let mut next = drag.initial;
            if handle != 2 && delta.x != 0. {
                let scale = time_scale(plot);
                let seconds = drag.initial[handle] * (delta.x / scale).exp();
                let p = params[handle];
                next[handle] = seconds.clamp(p.preview_plain(0.), p.preview_plain(1.));
            }
            if matches!(handle, 1 | 2) {
                next[2] = (drag.initial[2] - delta.y / plot.height()).clamp(0., 1.);
            }
            for (index, param) in params.iter().enumerate() {
                if next[index] != drag.preview[index] {
                    if !drag.editing[index] {
                        setter.begin_set_parameter(*param);
                        drag.editing[index] = true;
                    }
                    setter.set_parameter(*param, next[index]);
                }
            }
            drag.preview = next;
        }
        *values = drag.preview;
        was_editing = drag.editing.iter().any(|v| *v);
        if response.drag_stopped() || !response.is_pointer_button_down_on() {
            for (index, param) in params.iter().enumerate() {
                if drag.editing[index] {
                    setter.end_set_parameter(*param);
                }
            }
        } else {
            ui.ctx().data_mut(|data| data.insert_temp(id, drag));
        }
    }
    if response.double_clicked() && !was_editing {
        let param = params[handle];
        values[handle] = param.default_plain_value();
        super::set(Some(setter), param, values[handle]);
    }
}

fn graph(
    ui: &mut egui::Ui,
    bank: usize,
    plot: Rect,
    params: [&FloatParam; 4],
    setter: Option<&ParamSetter>,
) {
    let mut values = params.map(|p| p.unmodulated_plain_value());
    let initial = points(plot, values);
    let responses: [_; 4] = std::array::from_fn(|index| {
        let point = initial[index];
        let response = ui.interact(
            Rect::from_center_size(point, Vec2::splat(24.)),
            ui.id().with(("envelope", bank, index)),
            if setter.is_some() {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        if let Some(setter) = setter {
            edit_handle(ui, &response, index, plot, params, setter, &mut values);
        }
        response
    });

    let painter = ui.painter();
    painter.rect_filled(plot.expand(13.), 5., INSET);
    let grid = Stroke::new(1., Color32::from_rgb(58, 53, 44));
    for i in 0..=4 {
        let y = plot.bottom() - plot.height() * i as f32 / 4.;
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            grid,
        );
    }
    let handles = points(plot, values);
    let release_start = handles[2] + Vec2::new(HOLD / 2., 0.);
    painter.line_segment(
        [
            Pos2::new(release_start.x, plot.top()),
            Pos2::new(release_start.x, plot.bottom()),
        ],
        grid,
    );
    let path = [
        plot.left_bottom(),
        handles[0],
        handles[1],
        release_start,
        handles[3],
    ];
    for segment in path.windows(2) {
        let [a, b] = [segment[0], segment[1]];
        painter.add(egui::Shape::convex_polygon(
            vec![
                a,
                b,
                Pos2::new(b.x, plot.bottom()),
                Pos2::new(a.x, plot.bottom()),
            ],
            BRASS.gamma_multiply(0.16),
            Stroke::NONE,
        ));
    }
    painter.add(egui::Shape::line(path.to_vec(), Stroke::new(2., BRASS)));
    for (i, response) in responses.into_iter().enumerate() {
        let active = response.hovered() || response.dragged();
        let fill = if active { IVORY } else { BRASS };
        painter.circle_filled(handles[i], 9., fill);
        text(ui, handles[i], HANDLES[i], 11., INSET);
        let cursor = match i {
            1 => egui::CursorIcon::Move,
            2 => egui::CursorIcon::ResizeVertical,
            _ => egui::CursorIcon::ResizeHorizontal,
        };
        response.on_hover_cursor(cursor).on_hover_text(HELP[i]);
    }
    text(
        ui,
        Pos2::new(plot.right() - 22., plot.top() + 10.),
        "100%",
        10.,
        DIM,
    );
    text(
        ui,
        Pos2::new(release_start.x, plot.bottom() + 9.),
        "NOTE OFF",
        9.,
        DIM,
    );
}

pub(super) fn draw(
    ui: &mut egui::Ui,
    envelope: &EnvelopeControls,
    bank: usize,
    routing: &Routing<'_>,
    setter: Option<&ParamSetter>,
    plot: Rect,
    first_knob: Pos2,
    spacing: f32,
    scale: f32,
) {
    let params = [
        &envelope.attack,
        &envelope.decay,
        &envelope.sustain,
        &envelope.release,
    ];
    graph(ui, bank, plot, params, setter);
    for (i, param) in params.into_iter().enumerate() {
        let center = first_knob + Vec2::new(spacing * i as f32, 0.);
        let target = ENVELOPE_TARGET_START + 4 * bank + i;
        let live = routing.display.live_value(target, param);
        routed_knob(ui, center, param, NAMES[i], setter, routing, target, live, scale);
    }
}
