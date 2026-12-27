//! Alternate positions for the original hardware, shared with the compact editor.
use super::*;
pub(crate) fn draw(
    ui: &mut egui::Ui,
    c: &crate::UltraControls,
    index: usize,
    display: &crate::ultra::UltraDisplay,
    setter: Option<&ParamSetter>,
    color: bool,
) {
    let osc = &c.oscillators[index];
    let e = &osc.engine;
    let surface = Surface {
        origin: Pos2::new(0., 692.),
        scale: 1.,
    };
    let p = Faceplate {
        painter: ui.painter().clone(),
        ui,
        surface: &surface,
        setter,
    };
    let su = e.mode.value() == SynthesisMode::Su3;
    let knobs = e.transform_knobs.value();
    p.switch(
        (80., 130.),
        "MPE",
        &e.mpe,
        "OFF",
        "ON",
        "Per-note expression",
    );
    p.pitch_bend((166., 130.), e, display.engines[index].live_pitch());
    p.switch(
        (252., 130.),
        "BYPASS",
        &e.bypass,
        "OFF",
        "ON",
        "Bypass this oscillator’s engine",
    );
    p.switch(
        (221., 201.),
        "TRANSFORM CONTROL",
        &e.transform_knobs,
        "TOGGLES",
        "MIX KNOBS",
        "Choose toggles or mix knobs for CNOT and the other transforms",
    );
    let at = |i: usize| (393. + 133. * i as f32, 148.);
    if color {
        let numbered = |i: i32| if i == 0 { "OFF".into() } else { i.to_string() };
        p.stepped(at(0), "DYN", &e.dyn_mode, 8, numbered);
        p.stepped(at(1), "LAB", &e.lab_mode, 12, numbered);
        p.stepped(at(2), "MOTH", &e.moth_mode, 3, |i| {
            crate::MOTH_MODES[i as usize].into()
        });
        p.stepped(at(3), "ORDER", &e.color_order, 6, |i| {
            ColorOrder::LABELS[i as usize].into()
        });
        for (i, (name, amt, gate)) in [
            ("8D", &e.anna_amount, &e.anna),
            ("21 COLORS", &e.palette21_amount, &e.palette21),
            ("SUBHEX", &e.subhex_amount, &e.subhex),
            ("ICOSIK", &e.icosik_amount, &e.icosik),
        ]
        .into_iter()
        .enumerate()
        {
            p.transform(at(4 + i), name, knobs, amt, gate, false, true);
        }
        return;
    }
    let (rate, feedback, wet, level) = if su {
        (&e.su3_rate, &e.su3_feedback, &e.su3_wet, &e.su3_level)
    } else {
        (&e.rate, &e.feedback, &e.wet, &e.gain)
    };
    let midi = osc.trigger.value() == 1;
    let base = 1 + index * 8;
    let live = |offset: usize, param: &FloatParam| display.live_value(base + offset, param);
    let live_rate = display.live_offset(base).map(|offset| rate.value() * (offset * 8.).exp2());
    p.continuous(at(0), "CIRCUIT RATE", rate, live_rate, !midi, |v| {
        if midi {
            "WAITING FOR NOTE".into()
        } else {
            let sr = display.engines[index].sample_rate.load(Ordering::Relaxed) as f32;
            let scale = display.engines[index].live_pitch().map_or_else(|| e.pitch_scale(), crate::pitch_ratio);
            format!("{:.1} Hz", e.pitched_rate_with_scale(v, sr, scale))
        }
    });
    p.continuous(
        at(1), "FEEDBACK", feedback, display.engines[index].live_feedback(), true, percent,
    );
    p.engine_mixing(at(2), e, None, display.live_offset(base + 2));
    p.continuous(at(3), "DRY / WET", wet, live(5, wet), true, percent);
    p.continuous(at(4), "OUTPUT", level, display.engines[index].live_output_level(), true, percent);
    if su {
        p.continuous(at(5), "SU3 TWIST", &e.su3_twist, live(3, &e.su3_twist), true, |v| {
            format!("{:+.1} %", v * 100.)
        });
        p.continuous(at(6), "SU3 INPUT", &e.su3_drive, live(4, &e.su3_drive), true, percent);
    }
    p.transform(
        at(7),
        "SU(3)",
        knobs,
        &e.engine_blend,
        &e.mode,
        SynthesisMode::Original,
        SynthesisMode::Su3,
    );
    let trigger = osc.trigger.value();
    if button(
        p.ui,
        &p.painter,
        &surface,
        812.,
        235.,
        118.,
        ["RATE: FREE", "RATE: MIDI", "RATE: LOCK"][trigger as usize],
        false,
    )
    .clicked()
    {
        set(setter, &osc.trigger, (trigger + 1) % 3);
    }
    if button(
        p.ui,
        &p.painter,
        &surface,
        1210.,
        235.,
        150.,
        "RESET CIRCUIT",
        false,
    )
    .clicked()
    {
        display.engines[index]
            .reset_requested
            .store(true, Ordering::Relaxed);
    }
    p.ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(surface.rect(966., 235., 210., 27.))
            .id_salt("input"),
        |ui| {
            let feed = osc.audio_feed.value() as usize;
            let names = crate::ultra_params::AUDIO_FEEDS;
            let current = if feed == 0 {
                e.source
                    .normalized_value_to_string(e.source.unmodulated_normalized_value(), false)
                    .to_uppercase()
            } else {
                names[feed].to_string()
            };
            egui::ComboBox::from_id_salt("input")
                .selected_text(format!("INPUT  {current}"))
                .width(196.)
                .height(150.)
                .show_ui(ui, |ui| {
                    for (v, label) in [
                        (InputSource::Mid, "MID"),
                        (InputSource::Left, "LEFT"),
                        (InputSource::Right, "RIGHT"),
                        (InputSource::Side, "SIDE"),
                    ] {
                        if ui
                            .selectable_label(feed == 0 && e.source.value() == v, label)
                            .clicked()
                        {
                            set(setter, &osc.audio_feed, 0);
                            set(setter, &e.source, v);
                        }
                    }
                    for (i, label) in names.iter().enumerate().skip(1) {
                        if ui.selectable_label(feed == i, *label).clicked() {
                            set(setter, &osc.audio_feed, i as i32);
                        }
                    }
                });
        },
    );
}
