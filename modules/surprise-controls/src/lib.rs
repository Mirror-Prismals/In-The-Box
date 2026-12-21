//! Shared host parameters and native control surface for both filter banks.
use egui_baseview::egui::{self, Color32, Pos2, Rect, Vec2};
use nih_plug::prelude::*;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use surprise_dsp::Params as DspParams;
pub use surprise_dsp::{MeterBus, Settings};
#[derive(Params)]
pub struct SurpriseControls {
    #[id = "surprise_window"]
    pub window: IntParam,
    #[id = "surprise_focus"]
    pub focus: FloatParam,
    #[id = "surprise_expectation"]
    pub expectation: FloatParam,
    #[id = "surprise_strictness"]
    pub strictness: FloatParam,
    #[id = "surprise_learning"]
    pub learning: FloatParam,
    #[id = "surprise_memory"]
    pub memory: FloatParam,
    #[id = "surprise_forgetting"]
    pub forgetting: FloatParam,
    #[id = "surprise_recurrence"]
    pub recurrence: FloatParam,
    #[id = "surprise_mix"]
    pub mix: FloatParam,
    #[id = "surprise_trim"]
    pub trim: FloatParam,
    pub meter: Arc<MeterBus>,
    reset: AtomicU64,
}
impl Default for SurpriseControls {
    fn default() -> Self {
        let make = |i: usize| {
            let (min, max) = surprise_dsp::RANGES[i];
            let range = if (3..=5).contains(&i) {
                FloatRange::Skewed {
                    min: min as f32,
                    max: max as f32,
                    factor: FloatRange::skew_factor(-2.),
                }
            } else {
                FloatRange::Linear {
                    min: min as f32,
                    max: max as f32,
                }
            };
            let p = FloatParam::new(
                surprise_dsp::LABELS[i],
                surprise_dsp::PRESETS[0].0[i] as f32,
                range,
            );
            if (3..=5).contains(&i) {
                p.with_unit(" s")
            } else if i == 8 {
                p.with_unit(" dB")
            } else {
                p
            }
        };
        Self {
            window: crate::window_parameter(),
            focus: make(0),
            expectation: make(1),
            strictness: make(2),
            learning: make(3),
            memory: make(4),
            forgetting: make(5),
            recurrence: make(6),
            mix: make(7),
            trim: make(8),
            meter: Arc::new(MeterBus::default()),
            reset: AtomicU64::new(0),
        }
    }
}
impl SurpriseControls {
    pub fn floats(&self) -> [&FloatParam; 9] {
        [
            &self.focus,
            &self.expectation,
            &self.strictness,
            &self.learning,
            &self.memory,
            &self.forgetting,
            &self.recurrence,
            &self.mix,
            &self.trim,
        ]
    }
    pub fn settings(&self) -> Settings {
        Settings {
            window: surprise_dsp::Window::from_index(self.window.value()),
            params: DspParams(self.floats().map(|p| p.value() as f64)),
            reset: self.reset.load(Ordering::Relaxed),
            thermal: None,
            gravity: None,
            temporal: None,
        }
    }
    pub fn forget(&self) {
        self.reset.fetch_add(1, Ordering::Relaxed);
    }
}
fn set(p: &FloatParam, v: f32, setter: Option<&ParamSetter>) {
    if let Some(s) = setter {
        s.begin_set_parameter(p);
        s.set_parameter(p, v);
        s.end_set_parameter(p);
    }
}
pub fn plot(ui: &mut egui::Ui, c: &SurpriseControls) {
    let width = ui.available_width().max(80.);
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 86.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 4., ui.visuals().extreme_bg_color);
    let meter = c.meter.read();
    let unit = (width - 12.) / 16.;
    for i in 0..16 {
        let x = r.left() + 6. + i as f32 * unit;
        for (v, color, offset) in [
            (meter.input[i], Color32::from_rgb(145, 182, 255), 0.),
            (meter.surprise[i], Color32::from_rgb(239, 149, 101), 0.48),
        ] {
            let h = v.clamp(0., 1.) * (r.height() - 12.);
            p.rect_filled(
                Rect::from_min_max(
                    Pos2::new(x + offset * unit, r.bottom() - 6. - h),
                    Pos2::new(x + (offset + 0.40) * unit, r.bottom() - 6.),
                ),
                0.,
                color,
            );
        }
    }
    ui.small(format!(
        "{:.0}% RMS removed · {:.0}% recurrence{}",
        meter.confidence * 100.,
        meter.repeat * 100.,
        if meter.lag > 0. {
            format!(" · {:.3} s ago", meter.lag)
        } else {
            String::new()
        }
    ));
}
pub fn details(ui:&mut egui::Ui,c:&SurpriseControls,setter:Option<&ParamSetter>,label:&str){details_routed(ui,c,setter,label,|_,_,_|{});}
pub fn details_routed(ui:&mut egui::Ui,c:&SurpriseControls,setter:Option<&ParamSetter>,label:&str,mut route:impl FnMut(&egui::Ui,&egui::Response,usize)) {
    let id = ui.id().with(("surprise-controls", c as *const _ as usize));
    let mut open = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(id))
        .unwrap_or(false);
    if ui.button("Surprise controls…").clicked() {
        open = true;
    }
    if open {
        egui::Window::new(format!("Surprise · {label}")).id(id).open(&mut open).default_width(710.).resizable(true).vscroll(true).show(ui.ctx(),|ui|{plot(ui,c);window_selector(ui,&c.window,setter);latency_label_for(ui,&c.meter,surprise_dsp::Kind::Surprise,c.settings().window);ui.horizontal(|ui|{egui::ComboBox::from_id_salt("surprise-presets").selected_text("Preset").show_ui(ui,|ui|{for(i,name)in surprise_dsp::PRESET_NAMES.iter().enumerate(){if ui.selectable_label(false,*name).clicked(){for(p,v)in c.floats().into_iter().zip(surprise_dsp::PRESETS[i].0){set(p,v as f32,setter);}}}});if ui.button("Reset learning").clicked(){c.forget();}});ui.separator();egui::Grid::new("surprise-parameters").num_columns(3).spacing(Vec2::new(18.,14.)).show(ui,|ui|{for (i,p)in c.floats().iter().enumerate(){ui.vertical(|ui|{ui.set_width(205.);ui.label(surprise_dsp::LABELS[i]);let mut value=p.unmodulated_normalized_value();let response=ui.add(egui::Slider::new(&mut value,0.0..=1.0).show_value(false));route(ui,&response,i);if response.changed(){set(p,p.preview_plain(value),setter);}ui.small(p.normalized_value_to_string(value,true));});if i%3==2{ui.end_row();}}});ui.separator();ui.label("Surprise subtracts the forecast. Expected plays the forecast alone. Center passes the original. Expectation depth scales prediction; strictness rejects uncertain forecasts.");ui.label("Memory bounds the recurring-waveform search. Forgetting discounts older matches. Bypass keeps learning; Reset clears learned forecasts.");ui.small("Stereo, causal prediction · fixed analysis/worker delay · no external model or service");let late=c.meter.underruns.load(Ordering::Relaxed);if late>0{ui.small(format!("Late processing blocks: {late}"));}});
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, open));
}

mod thermal;
pub use thermal::{details as thermal_details, details_routed as thermal_details_routed, plot as thermal_plot, ThermalControls};

mod gravity;
pub use gravity::{details as gravity_details, details_routed as gravity_details_routed, plot as gravity_plot, GravityControls};

mod temporal;
pub use temporal::{details as temporal_details, details_routed as temporal_details_routed, plot as temporal_plot, TemporalControls};

/// Actual per-filter schedule, including the current sample rate and host block budget.
pub fn latency_label(ui: &mut egui_baseview::egui::Ui, bus: &MeterBus, kind: surprise_dsp::Kind) {
    if let Some(ms) = bus.latency_ms(kind) {
        ui.small(format!("Filter latency: {ms:.2} ms"));
    }
}

fn window_parameter() -> IntParam {
    IntParam::new("Analysis window", 2, IntRange::Linear { min: 0, max: 2 })
        .with_value_to_string(Arc::new(|v| {
            format!("{} samples", surprise_dsp::Window::from_index(v).samples())
        }))
        .non_automatable()
}
pub fn window_selector(ui: &mut egui::Ui, p: &IntParam, setter: Option<&ParamSetter>) {
    ui.horizontal(|ui| {
        ui.label("Analysis window");
        egui::ComboBox::from_id_salt("analysis-window")
            .selected_text(format!(
                "{} samples",
                surprise_dsp::Window::from_index(p.value()).samples()
            ))
            .show_ui(ui, |ui| {
                for (i, size) in [512, 1024, 2048].into_iter().enumerate() {
                    if ui
                        .selectable_label(p.value() == i as i32, format!("{size} samples"))
                        .clicked()
                    {
                        if let Some(setter) = setter {
                            setter.begin_set_parameter(p);
                            setter.set_parameter(p, i as i32);
                            setter.end_set_parameter(p);
                        }
                    }
                }
            });
    });
    ui.small("Smaller windows respond sooner; larger windows resolve bass frequencies more precisely. Changing size clears the filter history.");
}
pub fn latency_label_for(
    ui: &mut egui::Ui,
    bus: &MeterBus,
    kind: surprise_dsp::Kind,
    window: surprise_dsp::Window,
) {
    if let Some(ms) = bus.latency_ms_for(kind, window) {
        ui.small(format!("Filter latency: {ms:.2} ms"));
    }
}

pub fn restore_window_defaults(state: &mut nih_plug::prelude::PluginState, prefix: &str) {
    for kind in ["surprise", "thermal", "gravity", "temporal"] {
        for filter in 1..=2 {
            state
                .params
                .entry(format!("{prefix}{kind}_window_{filter}"))
                .or_insert(nih_plug::wrapper::state::ParamValue::I32(2));
        }
    }
}

pub mod motion;

/// Apply modulation in each control's normalized range without writing host parameters.
pub fn modulated_settings(mut settings:Settings,controls:&[&FloatParam],offsets:&[f32])->Settings {
    for (i,p) in controls.iter().enumerate() {
        let offset=offsets.get(i).copied().unwrap_or(0.);
        if offset==0. {continue;}
        let value=p.preview_plain((p.preview_normalized(p.value())+offset).clamp(0.,1.))as f64;
        if let Some(params)=settings.temporal.as_mut(){params.0[i]=value;}
        else if let Some(params)=settings.gravity.as_mut(){params.0[i]=value;}
        else if let Some(params)=settings.thermal.as_mut(){params.0[i]=value;}
        else {settings.params.0[i]=value;}
    }
    settings
}
