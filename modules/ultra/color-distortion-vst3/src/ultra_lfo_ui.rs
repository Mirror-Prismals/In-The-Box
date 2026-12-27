use super::{
    apply_float_edit, routed_knob, text, Routing, BRASS, DIM, INSET, IVORY,
    SIDEBAR_CENTER, SIDEBAR_LEFT, SIDEBAR_WIDTH,
};
use crate::{
    ultra_modulation::{waveform, HOLD_STEPS},
    ultra_params::{LfoControls, LFO_TARGET_START},
};
use egui_baseview::egui::{self, Color32, Pos2, Rect, Sense, Stroke};
use nih_plug::prelude::ParamSetter;
use std::sync::atomic::Ordering;

fn point(plot: Rect, phase: f32, value: f32) -> Pos2 {
    Pos2::new(
        plot.left() + phase * plot.width(),
        plot.center().y - value * plot.height() * 0.5,
    )
}

fn curve(plot: Rect, shape: u8, history: &[f32; HOLD_STEPS]) -> Vec<Pos2> {
    let at = |phase: f32| point(plot, phase, waveform(shape, phase as f64, 0.));
    match shape {
        1 => vec![at(0.), at(0.5), at(1.)],
        2 => vec![at(0.), at(1.)],
        3 => vec![at(0.), point(plot, 0.5, 1.), at(0.5), at(1.)],
        4 => history
            .iter()
            .enumerate()
            .flat_map(|(i, &value)| {
                let step = 1. / HOLD_STEPS as f32;
                [
                    point(plot, i as f32 * step, value),
                    point(plot, (i + 1) as f32 * step, value),
                ]
            })
            .collect(),
        _ => (0..=128).map(|i| at(i as f32 / 128.)).collect(),
    }
}

pub(super) fn draw(
    ui: &mut egui::Ui,
    lfo: &LfoControls,
    bank: usize,
    routing: &Routing<'_>,
    setter: Option<&ParamSetter>,
) {
    let display = &routing.display.lfos[bank];
    let load = |v: &std::sync::atomic::AtomicU32| f32::from_bits(v.load(Ordering::Relaxed));
    let shape = lfo.shape.value() as u8;
    let hz = load(&display.hz);
    let phase = load(&display.phase);
    let mut history = [0.; HOLD_STEPS];
    if shape == 4 {
        for (value, src) in history.iter_mut().zip(&display.history) {
            *value = load(src);
        }
    }
    let panel = Rect::from_min_max(
        Pos2::new(SIDEBAR_LEFT, 226.),
        Pos2::new(SIDEBAR_LEFT + SIDEBAR_WIDTH, 426.),
    );
    let plot = Rect::from_min_max(
        Pos2::new(panel.left() + 15., 256.),
        Pos2::new(panel.right() - 15., 395.),
    );
    let painter = ui.painter();
    painter.rect_filled(panel, 5., INSET);
    let grid = Stroke::new(1., Color32::from_rgb(58, 53, 44));
    for value in [-1., -0.5, 0., 0.5, 1.] {
        let y = point(plot, 0., value).y;
        painter.hline(
            plot.x_range(),
            y,
            if value == 0. {
                Stroke::new(1., BRASS.gamma_multiply(0.5))
            } else {
                grid
            },
        );
    }
    let divisions = if shape == 4 { HOLD_STEPS } else { 4 };
    for i in 0..=divisions {
        let x = point(plot, i as f32 / divisions as f32, 0.).x;
        painter.vline(x, plot.y_range(), grid);
        if shape != 4 {
            text(ui, Pos2::new(x, 411.), format!("{}°", i * 90), 10., DIM);
        }
    }
    if shape == 4 {
        text(
            ui,
            Pos2::new(plot.center().x, 411.),
            "RECENT STEPS",
            10.,
            DIM,
        );
    }
    let line = curve(plot, shape, &history);
    painter.add(egui::Shape::line(line, Stroke::new(2., BRASS)));
    let rate = if hz > 0. { hz } else { lfo.hz.value() };
    let label = if hz == 0. && lfo.sync.value() {
        lfo.beats.to_string()
    } else if rate >= 1000. {
        format!("{:.2} kHz", rate / 1000.)
    } else {
        format!("{rate:.2} Hz")
    };
    text(ui, Pos2::new(panel.right() - 60., 241.), label, 11., IVORY);
    if lfo.retrigger.value() && shape != 4 {
        let mut start = lfo.start_phase.value();
        let mut response = ui.interact(
            plot,
            ui.id().with(("lfo-phase", bank)),
            Sense::click_and_drag(),
        );
        if (response.clicked() || response.dragged()) && setter.is_some() {
            if let Some(pointer) = response.interact_pointer_pos() {
                start = ((pointer.x - plot.left()) / plot.width()).clamp(0., 1.) * 360.;
                response.mark_changed();
            }
        }
        apply_float_edit(setter, &lfo.start_phase, start, &response);
        let x = point(plot, start / 360., 0.).x;
        painter.vline(
            x,
            plot.y_range(),
            Stroke::new(1., IVORY.gamma_multiply(0.6)),
        );
        painter.circle_filled(Pos2::new(x, plot.top()), 4., IVORY);
        text(
            ui,
            Pos2::new(panel.left() + 60., 241.),
            format!("START {start:.0}°"),
            11.,
            IVORY,
        );
        response
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("Drag horizontally to set the MIDI retrigger phase");
    }
    // A fast phase cursor would strobe at the display refresh rate.
    if hz > 0. && hz <= 10. {
        let x = if shape == 4 {
            (HOLD_STEPS as f32 - 1. + phase) / HOLD_STEPS as f32
        } else {
            phase
        };
        let value = load(&routing.display.sources[4 + bank]);
        let pos = point(plot, x, value);
        painter.circle_filled(pos, 5., IVORY);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }
    for (slot, (param, name)) in [(&lfo.hz, "RATE"), (&lfo.beats, "SYNC RATE")]
        .into_iter()
        .enumerate()
    {
        let target = LFO_TARGET_START + 2 * bank + slot;
        routed_knob(
            ui,
            Pos2::new(SIDEBAR_CENTER - 100. + slot as f32 * 200., 494.),
            param,
            name,
            setter,
            routing,
            target,
            routing.display.live_value(target, param),
            0.75,
        );
    }
}
