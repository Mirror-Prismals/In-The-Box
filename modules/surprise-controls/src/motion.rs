//! Shared, fixed-capacity Macro and curved step-sequence sources.
use egui_baseview::egui::{self, Color32, Pos2, Sense, Stroke, Vec2};
use nih_plug::prelude::*;
pub const LABELS: [&str; 7] = [
    "Off", "Macro 1", "Macro 2", "Macro 3", "Macro 4", "Seq 1", "Seq 2",
];
#[derive(Params)]
pub struct Macro {
    #[id = "value"]
    pub value: FloatParam,
}
impl Default for Macro {
    fn default() -> Self {
        Self {
            value: FloatParam::new("Macro", 0., FloatRange::Linear { min: 0., max: 1. })
                .with_smoother(SmoothingStyle::Linear(10.)),
        }
    }
}
#[derive(Params)]
pub struct Step {
    #[id = "level"]
    pub level: FloatParam,
    #[id = "curve"]
    pub curve: FloatParam,
}
impl Default for Step {
    fn default() -> Self {
        Self {
            level: FloatParam::new("Level", 0., FloatRange::Linear { min: 0., max: 1. }),
            curve: FloatParam::new("Curve", 0., FloatRange::Linear { min: -1., max: 1. }),
        }
    }
}
#[derive(Params)]
pub struct Seq {
    #[id = "hz"]
    pub hz: FloatParam,
    #[id = "sync"]
    pub sync: BoolParam,
    #[id = "beats"]
    pub beats: FloatParam,
    #[id = "length"]
    pub length: IntParam,
    #[id = "hold"]
    pub hold: BoolParam,
    #[nested(array, group = "Step")]
    pub steps: [Step; 16],
}
pub fn beat_label(v: f32) -> String {
    for (b, label) in DIVISIONS {
        if (v - b).abs() < 0.001 {
            return label.into();
        }
    }
    format!("{v:.2} beats")
}
pub const DIVISIONS: [(f32, &str); 10] = [
    (0.0625, "1/64"),
    (0.125, "1/32"),
    (0.25, "1/16"),
    (0.5, "1/8"),
    (1., "1/4"),
    (2., "1/2"),
    (4., "1 bar"),
    (8., "2 bars"),
    (16., "4 bars"),
    (32., "8 bars"),
];
impl Default for Seq {
    fn default() -> Self {
        Self {
            hz: FloatParam::new(
                "Seq rate",
                1.,
                FloatRange::Linear {
                    min: 0.01,
                    max: 40.,
                },
            ),
            sync: BoolParam::new("DAW sync", false),
            beats: FloatParam::new(
                "Seq cycle",
                4.,
                FloatRange::Linear {
                    min: 0.0625,
                    max: 32.,
                },
            )
            .with_value_to_string(std::sync::Arc::new(beat_label)),
            length: IntParam::new("Steps", 8, IntRange::Linear { min: 2, max: 16 }),
            hold: BoolParam::new("Stepped", false),
            steps: std::array::from_fn(|i| {
                let mut s = Step::default();
                s.level = FloatParam::new(
                    "Level",
                    if i % 2 == 0 { 0. } else { 1. },
                    FloatRange::Linear { min: 0., max: 1. },
                );
                s
            }),
        }
    }
}
#[derive(Params, Default)]
pub struct Controls {
    #[nested(array, group = "Macro")]
    pub macros: [Macro; 4],
    #[nested(array, group = "Seq")]
    pub sequences: [Seq; 2],
}
#[derive(Clone, Copy)]
pub struct Sequence {
    pub hz: f32,
    pub sync: bool,
    pub beats: f32,
    pub length: usize,
    pub hold: bool,
    pub levels: [f32; 16],
    pub curves: [f32; 16],
}
#[derive(Clone, Copy)]
pub struct Config {
    pub macros: [f32; 4],
    pub sequences: [Sequence; 2],
}
impl Config {
    pub fn new(c: &Controls) -> Self {
        Self {
            macros: c.macros.each_ref().map(|m| m.value.value()),
            sequences: c.sequences.each_ref().map(|s| Sequence {
                hz: s.hz.value(),
                sync: s.sync.value(),
                beats: s.beats.value(),
                length: s.length.value().clamp(2, 16) as usize,
                hold: s.hold.value(),
                levels: s.steps.each_ref().map(|p| p.level.value()),
                curves: s.steps.each_ref().map(|p| p.curve.value()),
            }),
        }
    }
}
impl Sequence {
    pub fn at(&self, phase: f64) -> f32 {
        let p = phase.rem_euclid(1.) * self.length as f64;
        let i = p.floor() as usize;
        let t = (p - i as f64) as f32;
        let t = if self.hold {
            0.
        } else {
            t.powf(2f32.powf(self.curves[i] * 4.))
        };
        self.levels[i] + t * (self.levels[(i + 1) % self.length] - self.levels[i])
    }
}
#[derive(Default)]
pub struct Runtime {
    phase: [f64; 2],
    macros: [f32; 4],
}
impl Runtime {
    pub fn frame(&mut self, c: &Config, sr: f32, tempo: f32) -> [f32; 6] {
        let mut out = [0.; 6];
        let a = 1. - (-1. / (sr * 0.01)).exp();
        for i in 0..4 {
            self.macros[i] += a * (c.macros[i] - self.macros[i]);
            out[i] = self.macros[i];
        }
        for i in 0..2 {
            let s = c.sequences[i];
            out[4 + i] = s.at(self.phase[i]);
            let hz = if s.sync {
                (if tempo.is_finite() && tempo > 0. {
                    tempo
                } else {
                    120.
                }) / (60. * s.beats.max(0.0625))
            } else {
                s.hz
            };
            self.phase[i] = (self.phase[i] + hz as f64 / sr as f64).rem_euclid(1.);
        }
        out
    }
}
fn set<P: Param>(setter: Option<&ParamSetter>, p: &P, v: P::Plain) {
    if let Some(s) = setter {
        s.begin_set_parameter(p);
        s.set_parameter(p, v);
        s.end_set_parameter(p);
    }
}
pub fn timing(
    ui: &mut egui::Ui,
    hz: &FloatParam,
    sync: &BoolParam,
    beats: &FloatParam,
    setter: Option<&ParamSetter>,
) {
    ui.horizontal(|ui| {
        let mut on = sync.value();
        if ui
            .add_enabled(setter.is_some(), egui::Checkbox::new(&mut on, "DAW sync"))
            .changed()
        {
            set(setter, sync, on);
        }
        if on {
            egui::ComboBox::from_id_salt(("division", beats as *const _ as usize))
                .selected_text(beat_label(beats.value()))
                .show_ui(ui, |ui| {
                    for (v, label) in DIVISIONS {
                        if ui
                            .selectable_label((beats.value() - v).abs() < 0.001, label)
                            .clicked()
                        {
                            set(setter, beats, v);
                        }
                    }
                });
        } else {
            let mut v = hz.value();
            if ui
                .add_enabled(
                    setter.is_some(),
                    egui::DragValue::new(&mut v)
                        .range(0.01..=40.)
                        .speed(0.01)
                        .suffix(" Hz"),
                )
                .changed()
            {
                set(setter, hz, v);
            }
        }
    });
}
pub fn sequences(
    ui: &mut egui::Ui,
    c: &Controls,
    setter: Option<&ParamSetter>,
    mut source: impl FnMut(&mut egui::Ui, usize),
) {
    let id = ui.id().with("seq-selection");
    let mut n = ui.ctx().data(|d| d.get_temp::<usize>(id)).unwrap_or(0);
    ui.horizontal(|ui| {
        for i in 0..2 {
            ui.selectable_value(&mut n, i, format!("Seq {}", i + 1));
            source(ui, i + 4);
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, n));
    let s = &c.sequences[n];
    timing(ui, &s.hz, &s.sync, &s.beats, setter);
    ui.horizontal(|ui| {
        let mut len = s.length.value();
        if ui
            .add_enabled(
                setter.is_some(),
                egui::DragValue::new(&mut len)
                    .range(2..=16)
                    .prefix("Steps "),
            )
            .changed()
        {
            set(setter, &s.length, len);
        }
        let mut hold = s.hold.value();
        if ui
            .add_enabled(setter.is_some(), egui::Checkbox::new(&mut hold, "Stepped"))
            .changed()
        {
            set(setter, &s.hold, hold);
        }
    });
    let length = s.length.value() as usize;
    let config = Config::new(c).sequences[n];
    let (r, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 145.),
        Sense::click_and_drag(),
    );
    let p = ui.painter_at(r);
    p.rect_filled(r, 4., Color32::from_gray(20));
    let points = (0..=256)
        .map(|i| {
            let x = i as f64 / 256.;
            Pos2::new(
                r.left() + x as f32 * r.width(),
                r.bottom() - config.at(x.min(0.999999)) * r.height(),
            )
        })
        .collect();
    p.add(egui::Shape::line(
        points,
        Stroke::new(1.5, Color32::LIGHT_BLUE),
    ));
    if response.is_pointer_button_down_on() {
        if let Some(pos) = response.interact_pointer_pos() {
            let i = (((pos.x - r.left()) / r.width()).clamp(0., 0.99999) * length as f32) as usize;
            let v = (1. - (pos.y - r.top()) / r.height()).clamp(0., 1.);
            set(setter, &s.steps[i].level, v);
        }
    }
    ui.small("Draw step levels above. Curves shape each segment toward the next step. Rate is one complete cycle.");
    egui::ScrollArea::vertical()
        .max_height(155.)
        .id_salt("seq-curves")
        .show(ui, |ui| {
            for i in 0..length {
                ui.horizontal(|ui| {
                    ui.label(format!("{}", i + 1));
                    let mut v = s.steps[i].level.value();
                    if ui
                        .add_enabled(
                            setter.is_some(),
                            egui::Slider::new(&mut v, 0.0..=1.).text("Level"),
                        )
                        .changed()
                    {
                        set(setter, &s.steps[i].level, v);
                    }
                    let mut v = s.steps[i].curve.value();
                    if ui
                        .add_enabled(
                            setter.is_some(),
                            egui::DragValue::new(&mut v)
                                .range(-1.0..=1.)
                                .speed(0.01)
                                .prefix("Curve "),
                        )
                        .changed()
                    {
                        set(setter, &s.steps[i].curve, v);
                    }
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cfg() -> Config {
        Config::new(&Controls::default())
    }
    #[test]
    fn curved_segments_hit_levels_and_wrap_without_overshoot() {
        let mut s = cfg().sequences[0];
        s.length = 2;
        s.levels[0] = 0.;
        s.levels[1] = 1.;
        assert_eq!(s.at(0.), 0.);
        assert_eq!(s.at(0.5), 1.);
        assert_eq!(s.at(1.), 0.);
        let linear = s.at(0.25);
        s.curves[0] = 1.;
        assert!(s.at(0.25) < linear);
        s.curves[0] = -1.;
        assert!(s.at(0.25) > linear);
        for i in 0..1000 {
            assert!((0.0..=1.0).contains(&s.at(i as f64 / 1000.)));
        }
        s.hold = true;
        assert_eq!(s.at(0.49), 0.);
        assert_eq!(s.at(0.99), 1.);
    }
    #[test]
    fn seq_sync_uses_host_tempo_and_macros_remain_independent() {
        let mut c = cfg();
        c.macros = [1., 0.5, 0.25, 0.];
        c.sequences[0].sync = true;
        c.sequences[0].beats = 1.;
        c.sequences[0].length = 2;
        c.sequences[1].sync = false;
        c.sequences[1].hz = 1.;
        c.sequences[1].length = 2;
        let mut r = Runtime::default();
        let mut out = [0.; 6];
        for _ in 0..12001 {
            out = r.frame(&c, 48000., 120.);
        }
        assert!((out[4] - 1.).abs() < 0.001);
        assert!((out[5] - 0.5).abs() < 0.001);
        for i in 0..4 {
            assert!((out[i] - c.macros[i]).abs() < 0.0001);
        }
        let mut r = Runtime::default();
        for _ in 0..12001 {
            out = r.frame(&c, 48000., 60.);
        }
        assert!((out[4] - 0.5).abs() < 0.001);
    }
    #[test]
    fn new_parameters_have_unique_ids_and_a_persistent_shape() {
        let c = Controls::default();
        let map = c.param_map();
        let ids: std::collections::HashSet<_> = map.iter().map(|x| &x.0).collect();
        assert_eq!(ids.len(), map.len());
        assert_eq!(c.macros.len(), 4);
        assert_eq!(c.sequences.len(), 2);
        assert_eq!(c.sequences[0].steps.len(), 16);
        assert_eq!(beat_label(1.), "1/4");
        assert_eq!(beat_label(4.), "1 bar");
    }
}
