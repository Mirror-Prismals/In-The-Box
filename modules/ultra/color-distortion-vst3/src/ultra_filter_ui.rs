use super::{
    check, choice, filter_choice, filter_input, set, routed_knob, text, within, FilterControls,
    Routing, UltraControls, BRASS, DIM, INSET, IVORY, SIDEBAR_LEFT as LEFT, SIDEBAR_WIDTH as WIDTH,
};
use crate::{circuit, circuit_params, ultra_params};
use egui_baseview::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;
use surprise_dsp::Kind;

const CYAN: Color32 = Color32::from_rgb(113, 212, 213);
const GOLD: Color32 = Color32::from_rgb(245, 182, 88);
const GRID: Color32 = Color32::from_rgb(57, 56, 49);

pub(super) fn draw(
    ui: &mut egui::Ui,
    controls: &UltraControls,
    bank: &mut usize,
    routing: &Routing<'_>,
    setter: Option<&ParamSetter>,
) {
    within(ui, LEFT, 194., WIDTH, 26., "filter_number", |ui| {
        ui.horizontal(|ui| {
            for (i, label) in ["FILTER A", "FILTER B"].into_iter().enumerate() {
                ui.selectable_value(bank, i, label);
            }
            check(ui, &controls.filters[*bank].enabled, "ENABLED", setter);
            choice(
                ui,
                &controls.filter_order,
                &["Parallel", "A to B", "B to A"],
                96.,
                setter,
            );
        });
    });
    let n = *bank;
    let filter = &controls.filters[n];
    within(ui, LEFT, 222., WIDTH, 26., ("filter_feed", n), |ui| {
        filter_input(ui, filter, setter);
    });
    within(ui, LEFT, 250., WIDTH, 26., ("filter_shape", n), |ui| {
        ui.horizontal(|ui| {
            filter_choice(ui, filter, setter);
            if filter.design().is_some() {
                check(ui, &filter.oversample, "2× oversampling", setter);
            }
        });
    });
    let graph = Rect::from_min_size(Pos2::new(LEFT, 280.), Vec2::new(WIDTH, 92.));
    if let Some(kind) = filter.spectral_kind() {
        spectral_plot(ui, graph, filter, kind);
    } else if filter.design().is_some() {
        circuit_plot(ui, graph, routing, n);
    } else {
        classic(
            ui,
            Rect::from_min_max(graph.min, Pos2::new(graph.right(), 455.)),
            filter,
            n,
            routing,
            setter,
            false,
        );
        return;
    }
    within(ui, LEFT, 377., WIDTH, 25., ("filter_tools", n), |ui| {
        tools(ui, filter, setter);
    });
    special_knobs(
        ui,
        filter,
        n,
        routing,
        setter,
        Pos2::new(LEFT, 402.),
        WIDTH,
        false,
    );
}

#[cfg(feature = "rack-preview")]
pub(super) fn draw_compact(
    ui: &mut egui::Ui,
    controls: &UltraControls,
    bank: usize,
    routing: &Routing<'_>,
    setter: Option<&ParamSetter>,
) {
    let filter = &controls.filters[bank];
    within(ui, 292., 785., 355., 165., "filter", |ui| {
        filter_input(ui, filter, setter);
        ui.horizontal(|ui| {
            filter_choice(ui, filter, setter);
            check(ui, &filter.enabled, "ENABLED", setter);
        });
        ui.horizontal(|ui| {
            choice(
                ui,
                &controls.filter_order,
                &["Parallel", "A to B", "B to A"],
                100.,
                setter,
            );
            if filter.design().is_some() {
                check(ui, &filter.oversample, "2× oversampling", setter);
            }
        });
        tools(ui, filter, setter);
    });
    if filter.design().is_some() || filter.spectral_kind().is_some() {
        special_knobs(
            ui,
            filter,
            bank,
            routing,
            setter,
            Pos2::new(660., 781.),
            725.,
            true,
        );
    } else {
        let graph = Rect::from_min_size(Pos2::new(660., 789.), Vec2::new(360., 144.));
        classic(ui, graph, filter, bank, routing, setter, true);
    }
}

fn preset(ui: &mut egui::Ui, names: &[&str]) -> Option<usize> {
    let mut selected = None;
    egui::ComboBox::from_id_salt("filter-preset")
        .selected_text("Preset")
        .width(86.)
        .show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                if ui.selectable_label(false, *name).clicked() {
                    selected = Some(i);
                }
            }
        });
    selected
}

fn tools(ui: &mut egui::Ui, f: &FilterControls, setter: Option<&ParamSetter>) {
    ui.horizontal(|ui| {
        if let Some(k) = f.design() {
            let design = &circuit::DESIGNS[k];
            let names: Vec<_> = design.patches.iter().map(|patch| patch.name).collect();
            if let Some(i) = preset(ui, &names) {
                for (ctrl, &value) in f.banks[k].controls.iter().zip(design.patches[i].values) {
                    if ctrl.value.value() != value {
                        set(setter, &ctrl.value, value);
                    }
                }
            }
            return;
        }
        let Some(kind) = f.spectral_kind() else {
            return;
        };
        let (window, names, action) = match kind {
            Kind::Surprise => (
                &f.surprise.window,
                &surprise_dsp::PRESET_NAMES,
                "Reset learning",
            ),
            Kind::Thermal => (
                &f.thermal.window,
                &thermal_dsp::PRESET_NAMES,
                "Reset motion",
            ),
            Kind::Gravity => (
                &f.gravity.window,
                &gravity_dsp::PRESET_NAMES,
                "Zero gravity",
            ),
            Kind::Temporal => (
                &f.temporal.window,
                &temporal_dsp::PRESET_NAMES,
                "Flatten time",
            ),
        };
        ui.label("Analysis window");
        choice(
            ui,
            window,
            &["512 samples", "1024 samples", "2048 samples"],
            94.,
            setter,
        );
        if let Some(i) = preset(ui, names) {
            let values: &[f64] = match kind {
                Kind::Surprise => &surprise_dsp::PRESETS[i].0,
                Kind::Thermal => &thermal_dsp::PRESETS[i].0,
                Kind::Gravity => &gravity_dsp::PRESETS[i].0,
                Kind::Temporal => &temporal_dsp::PRESETS[i].0,
            };
            for ((param, _), &value) in spectral_parameters(f, kind).iter().zip(values) {
                set(setter, *param, value as f32);
            }
        }
        if ui.small_button(action).clicked() {
            match kind {
                Kind::Surprise => f.surprise.forget(),
                Kind::Thermal => f.thermal.forget(),
                Kind::Gravity => set(setter, &f.gravity.gravity, 0.),
                Kind::Temporal => {
                    set(setter, &f.temporal.dispersion, 0.);
                    set(setter, &f.temporal.tide, 0.);
                }
            }
        }
    });
}

fn spectral_parameters(f: &FilterControls, kind: Kind) -> Vec<(&FloatParam, &'static str)> {
    match kind {
        Kind::Surprise => f
            .surprise
            .floats()
            .into_iter()
            .zip([
                "Focus",
                "Expectation",
                "Strictness",
                "Learning",
                "Memory",
                "Forgetting",
                "Recurrence",
                "Wet mix",
                "Wet trim",
            ])
            .collect(),
        Kind::Thermal => f
            .thermal
            .floats()
            .into_iter()
            .zip([
                "Temperature",
                "Pressure",
                "Viscosity",
                "Crystal",
                "Lattice",
                "Turbulence",
                "Ionization",
                "Wet mix",
                "Wet trim",
            ])
            .collect(),
        Kind::Gravity => f
            .gravity
            .floats()
            .into_iter()
            .zip([
                "Center",
                "Gravity",
                "Horizon",
                "Inertia",
                "Mass",
                "Transients",
                "Wet mix",
                "Wet trim",
            ])
            .collect(),
        Kind::Temporal => f
            .temporal
            .floats()
            .into_iter()
            .zip([
                "Density",
                "Dispersion",
                "Curvature",
                "Compression",
                "Recombine",
                "Tide",
                "Rate",
                "Wet mix",
                "Wet trim",
            ])
            .collect(),
    }
}

fn special_knobs(
    ui: &mut egui::Ui,
    f: &FilterControls,
    bank: usize,
    routing: &Routing<'_>,
    setter: Option<&ParamSetter>,
    origin: Pos2,
    width: f32,
    compact: bool,
) {
    let (start, params) = if let Some(k) = f.design() {
        let params = f.banks[k]
            .controls
            .iter()
            .zip(circuit::DESIGNS[k].fields)
            .map(|(ctrl, field)| (&ctrl.value, field.name))
            .collect();
        (circuit_params::first(bank, k), params)
    } else if let Some(kind) = f.spectral_kind() {
        (
            ultra_params::spectral_start(bank, kind),
            spectral_parameters(f, kind),
        )
    } else {
        return;
    };
    let columns = if compact {
        params.len().div_ceil(2)
    } else if params.len() > 9 {
        4
    } else {
        3
    };
    let spacing = width / columns as f32;
    for (i, (param, label)) in params.into_iter().enumerate() {
        let target = start + i;
        let live = if f.design().is_some() {
            let v = f32::from_bits(routing.display.circuit_values[bank][i].load(Ordering::Relaxed));
            v.is_finite().then_some(v)
        } else {
            routing.display.live_value(target, param)
        };
        let center = origin
            + Vec2::new(
                (i % columns) as f32 * spacing + spacing / 2.,
                34. + (i / columns) as f32 * 76.,
            );
        routed_knob(ui, center, param, label, setter, routing, target, live, 0.46);
    }
}

fn spectral_plot(ui: &egui::Ui, rect: Rect, f: &FilterControls, kind: Kind) {
    let meter = f.surprise.meter.read();
    let p = ui.painter();
    p.rect_filled(rect, 5., INSET);
    let (a, b, summary) = match kind {
        Kind::Surprise => (
            "Input",
            "Surprise",
            format!("{:.0}% removed", meter.confidence * 100.),
        ),
        Kind::Thermal => ("Input", "Thermal", format!("{:+.2} st", meter.confidence)),
        Kind::Gravity => (
            "Input",
            "Gravity",
            format!("{:+.2} oct · {:.0} Hz", meter.confidence, meter.lag),
        ),
        Kind::Temporal => (
            "Delay",
            "Energy",
            format!("Spread {:.0} ms", meter.confidence * 1000.),
        ),
    };
    text(ui, rect.min + Vec2::new(30., 12.), a, 10., CYAN);
    text(ui, rect.min + Vec2::new(90., 12.), b, 10., GOLD);
    text(
        ui,
        rect.right_top() + Vec2::new(-75., 12.),
        summary,
        10.,
        IVORY,
    );
    let plot = Rect::from_min_max(rect.min + Vec2::new(9., 23.), rect.max - Vec2::new(9., 8.));
    let step = plot.width() / 16.;
    for i in 0..16 {
        let x = plot.left() + step * i as f32;
        let input = if kind == Kind::Temporal {
            meter.input[i] / 1.5
        } else {
            meter.input[i]
        };
        for (value, offset, color) in [(input, 0.1, CYAN), (meter.surprise[i], 0.52, GOLD)] {
            let height = value.clamp(0., 1.) * plot.height();
            let bar = Rect::from_min_size(
                Pos2::new(x + step * offset, plot.bottom() - height),
                Vec2::new(step * 0.36, height),
            );
            p.rect_filled(bar, 1., color);
        }
    }
    p.hline(plot.x_range(), plot.bottom(), Stroke::new(1., GRID));
}

fn circuit_plot(ui: &egui::Ui, rect: Rect, routing: &Routing<'_>, bank: usize) {
    let p = ui.painter();
    p.rect_filled(rect, 5., INSET);
    text(ui, rect.min + Vec2::new(40., 12.), "Output L", 10., CYAN);
    text(ui, rect.min + Vec2::new(101., 12.), "Output R", 10., GOLD);
    let plot = Rect::from_min_max(rect.min + Vec2::new(9., 23.), rect.max - Vec2::new(9., 8.));
    let trace = &routing.display.circuit_trace[bank];
    p.hline(plot.x_range(), plot.center().y, Stroke::new(1., GRID));
    for (channel, color) in [CYAN, GOLD].into_iter().enumerate() {
        let points = trace
            .iter()
            .enumerate()
            .map(|(i, frame)| {
                let value = f32::from_bits(frame[channel].load(Ordering::Relaxed));
                let x = plot.left() + plot.width() * i as f32 / (trace.len() - 1) as f32;
                Pos2::new(
                    x,
                    plot.center().y - value.clamp(-1., 1.) * plot.height() * 0.5,
                )
            })
            .collect();
        p.add(egui::Shape::line(points, Stroke::new(1.5, color)));
    }
}

fn classic(
    ui: &mut egui::Ui,
    graph: Rect,
    f: &FilterControls,
    bank: usize,
    routing: &Routing<'_>,
    setter: Option<&ParamSetter>,
    compact: bool,
) {
    let d = routing.display;
    let start = ultra_params::FILTER_TARGET_START + 2 * bank;
    let wet_target = ultra_params::FILTER_WET_START + bank;
    let graph_value = |param: &FloatParam, target, live: Option<f32>| {
        live.filter(|_| routing.knob_range(target).is_none()).unwrap_or_else(|| param.value())
    };
    let cutoff = graph_value(&f.cutoff, start, d.filter_value(bank, 0));
    let resonance = graph_value(&f.resonance, start + 1, d.filter_value(bank, 1));
    let sr = d.engines[0].sample_rate.load(Ordering::Relaxed) as f32;
    let wet = graph_value(&f.wet, wet_target, d.filter_mix(bank));
    response_plot(ui, graph, f, cutoff, resonance, wet, sr, setter);
    let centers = if compact {
        [
            Pos2::new(1090., 863.),
            Pos2::new(1210., 863.),
            Pos2::new(1330., 863.),
        ]
    } else {
        [
            Pos2::new(LEFT + WIDTH / 6., 535.),
            Pos2::new(LEFT + WIDTH / 2., 535.),
            Pos2::new(LEFT + WIDTH * 5. / 6., 535.),
        ]
    };
    let controls = [
        (&f.cutoff, "CUTOFF", start, d.filter_value(bank, 0)),
        (
            &f.resonance,
            "RESONANCE",
            start + 1,
            d.filter_value(bank, 1),
        ),
        (
            &f.wet,
            "DRY / WET",
            wet_target,
            d.filter_mix(bank),
        ),
    ];
    for (center, (param, label, target, live)) in centers.into_iter().zip(controls) {
        routed_knob(ui, center, param, label, setter, routing, target, live, 0.85);
    }
}

// The state-variable filter uses a bilinear transform. Evaluate its transfer
// function on the same warped frequency axis as the audio coefficients.
fn response(mode: u8, hz: f32, cutoff: f32, resonance: f32, wet: f32, sr: f32) -> f32 {
    use std::f32::consts::PI;
    let cutoff = cutoff.clamp(20., sr * 0.45);
    if mode == FilterControls::COMB_MODE {
        let delay = sr / cutoff;
        let fraction = delay.fract();
        let a = 2. * PI * hz / sr * delay.floor();
        let b = a + 2. * PI * hz / sr;
        let feedback = 0.35 + 0.60 * resonance;
        let real = 1. - feedback * ((1. - fraction) * a.cos() + fraction * b.cos());
        let imag = feedback * ((1. - fraction) * a.sin() + fraction * b.sin());
        return mixed_db((real, imag), (1. - feedback, 0.), wet);
    }
    let warped = (PI * hz.min(sr * 0.499) / sr).tan() / (PI * cutoff / sr).tan();
    let real = 1. - warped * warped;
    let imag = warped / (0.5 + 19.5 * resonance * resonance);
    if mode == FilterControls::ALL_PASS_MODE && wet == 1. {
        return -2. * imag.atan2(real).to_degrees();
    }
    let numerator = match mode {
        0 => (1., 0.),
        1 => (-warped * warped, 0.),
        2 => (0., warped),
        FilterControls::ALL_PASS_MODE => (real, -imag),
        _ => (real, 0.),
    };
    mixed_db((real, imag), numerator, wet)
}

// Mix the complex responses before taking magnitude so phase cancellation is visible.
fn mixed_db(den: (f32, f32), num: (f32, f32), wet: f32) -> f32 {
    let real = (1. - wet) * den.0 + wet * num.0;
    let imag = (1. - wet) * den.1 + wet * num.1;
    20. * (real.hypot(imag) / den.0.hypot(den.1)).max(0.00001).log10()
}

#[test]
fn all_pass_graph_shows_cancellation_at_half_wet() {
    let at_cutoff = |wet| {
        response(
            FilterControls::ALL_PASS_MODE,
            1000.,
            1000.,
            0.4,
            wet,
            48000.,
        )
    };
    assert_eq!(at_cutoff(0.), 0.);
    assert!(at_cutoff(0.5) < -90.);
    assert_eq!(at_cutoff(1.), -180.);
}

fn response_plot(
    ui: &mut egui::Ui,
    rect: Rect,
    f: &FilterControls,
    cutoff: f32,
    resonance: f32,
    wet: f32,
    sr: f32,
    setter: Option<&ParamSetter>,
) {
    let mode = f.mode();
    let phase = mode == FilterControls::ALL_PASS_MODE && wet == 1.;
    let plot = Rect::from_min_max(
        rect.min + Vec2::new(33., 12.),
        rect.max - Vec2::new(14., 24.),
    );
    let end = (sr * 0.49).min(20000.);
    let x = |hz: f32| plot.left() + plot.width() * (hz / 20.).ln() / (end / 20.).ln();
    let y = |value: f32| {
        let normalized = if phase {
            -value / 360.
        } else {
            (30. - value) / 78.
        };
        plot.top() + plot.height() * normalized.clamp(0., 1.)
    };
    let p = ui.painter();
    p.rect_filled(rect, 5., INSET);
    for (hz, label) in [
        (20., "20"),
        (100., "100"),
        (1000., "1k"),
        (10000., "10k"),
        (20000., "20k"),
    ] {
        if hz > end {
            continue;
        }
        p.vline(x(hz), plot.y_range(), Stroke::new(1., GRID));
        text(ui, Pos2::new(x(hz), plot.bottom() + 12.), label, 10., DIM);
    }
    let levels = if phase {
        [0., -90., -180., -270., -360.]
    } else {
        [24., 0., -12., -24., -48.]
    };
    for level in levels {
        let line = if level == 0. {
            BRASS.gamma_multiply(0.6)
        } else {
            GRID
        };
        p.hline(plot.x_range(), y(level), Stroke::new(1., line));
        let label = if phase {
            format!("{level:.0}°")
        } else {
            format!("{level:.0}")
        };
        text(ui, Pos2::new(rect.left() + 16., y(level)), label, 9., DIM);
    }
    let color = if f.enabled.value() { GOLD } else { DIM };
    let points = (0..=360)
        .map(|i| {
            let hz = 20. * (end / 20.).powf(i as f32 / 360.);
            Pos2::new(x(hz), y(response(mode, hz, cutoff, resonance, wet, sr)))
        })
        .collect();
    p.add(egui::Shape::line(points, Stroke::new(1.8, color)));
    let marker = Pos2::new(
        x(cutoff.min(end)),
        y(response(mode, cutoff, cutoff, resonance, wet, sr)),
    );
    p.vline(
        marker.x,
        plot.y_range(),
        Stroke::new(1., color.gamma_multiply(0.6)),
    );
    p.circle_filled(marker, 4., color);
    let gesture = ui.interact(
        plot,
        ui.id().with(("filter-response", f as *const _ as usize)),
        Sense::click_and_drag(),
    );
    if let Some(setter) = setter {
        if gesture.drag_started() {
            setter.begin_set_parameter(&f.cutoff);
            setter.begin_set_parameter(&f.resonance);
        }
        if gesture.dragged() {
            if let Some(pos) = gesture.interact_pointer_pos() {
                let fraction = ((pos.x - plot.left()) / plot.width()).clamp(0., 1.);
                let hz = 20. * (end / 20.).powf(fraction);
                setter.set_parameter(&f.cutoff, hz);
                setter.set_parameter(
                    &f.resonance,
                    ((plot.bottom() - pos.y) / plot.height()).clamp(0., 1.),
                );
            }
        }
        if gesture.drag_stopped() {
            setter.end_set_parameter(&f.cutoff);
            setter.end_set_parameter(&f.resonance);
        }
    }
    gesture.on_hover_text("Drag horizontally for cutoff and vertically for resonance.");
}
