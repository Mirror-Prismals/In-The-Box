//! Shared host parameters and native control surface for both filter banks.
use egui_baseview::egui::{self, Color32, Pos2, Rect, Vec2};
use nih_plug::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
pub use surprise_dsp::{MeterBus, Settings};
use thermal_dsp::Params as DspParams;
#[derive(Params)]
pub struct ThermalControls {
    #[id = "thermal_window"]
    pub window: IntParam,
    #[id = "thermal_temperature"]
    pub temperature: FloatParam,
    #[id = "thermal_pressure"]
    pub pressure: FloatParam,
    #[id = "thermal_viscosity"]
    pub viscosity: FloatParam,
    #[id = "thermal_crystal"]
    pub crystal: FloatParam,
    #[id = "thermal_lattice"]
    pub lattice: FloatParam,
    #[id = "thermal_turbulence"]
    pub turbulence: FloatParam,
    #[id = "thermal_ionization"]
    pub ionization: FloatParam,
    #[id = "thermal_mix"]
    pub mix: FloatParam,
    #[id = "thermal_trim"]
    pub trim: FloatParam,
    reset: AtomicU64,
}
impl Default for ThermalControls {
    fn default() -> Self {
        let make = |i: usize| {
            let (min, max) = thermal_dsp::RANGES[i];
            let range = if i == 4 {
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
                thermal_dsp::LABELS[i],
                thermal_dsp::PRESETS[1].0[i] as f32,
                range,
            );
            if i == 4 {
                p.with_unit(" Hz")
            } else if i == 8 {
                p.with_unit(" dB")
            } else {
                p
            }
        };
        Self {
            window: crate::window_parameter(),
            temperature: make(0),
            pressure: make(1),
            viscosity: make(2),
            crystal: make(3),
            lattice: make(4),
            turbulence: make(5),
            ionization: make(6),
            mix: make(7),
            trim: make(8),
            reset: AtomicU64::new(0),
        }
    }
}
impl ThermalControls {
    pub fn floats(&self) -> [&FloatParam; 9] {
        [
            &self.temperature,
            &self.pressure,
            &self.viscosity,
            &self.crystal,
            &self.lattice,
            &self.turbulence,
            &self.ionization,
            &self.mix,
            &self.trim,
        ]
    }
    pub fn settings(&self) -> Settings {
        let mut settings = Settings::thermal(
            DspParams(self.floats().map(|p| p.value() as f64)),
            self.reset.load(Ordering::Relaxed),
        );
        settings.window = surprise_dsp::Window::from_index(self.window.value());
        settings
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
pub fn plot(ui: &mut egui::Ui, _c: &ThermalControls, bus: &MeterBus) {
    let width = ui.available_width().max(80.);
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 86.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 4., ui.visuals().extreme_bg_color);
    let meter = bus.read();
    let unit = (width - 12.) / 16.;
    for i in 0..16 {
        let x = r.left() + 6. + i as f32 * unit;
        for (v, color, offset) in [
            (meter.input[i], Color32::from_rgb(145, 182, 255), 0.),
            (meter.surprise[i], Color32::from_rgb(239, 158, 216), 0.48),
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
        "Mean motion: {:.2} st · {}",
        meter.confidence,
        thermal_dsp::PRESET_NAMES
            .iter()
            .zip(meter.weights)
            .filter(|(_, w)| *w > 0.005)
            .map(|(name, w)| format!("{name} {:.0}%", w * 100.))
            .collect::<Vec<_>>()
            .join(" / ")
    ));
}

pub fn details(ui:&mut egui::Ui,c:&ThermalControls,setter:Option<&ParamSetter>,label:&str,bus:&MeterBus){details_routed(ui,c,setter,label,bus,|_,_,_|{});}
pub fn details_routed(ui:&mut egui::Ui,c:&ThermalControls,setter:Option<&ParamSetter>,label:&str,bus:&MeterBus,mut route:impl FnMut(&egui::Ui,&egui::Response,usize)) {
    let id = ui.id().with(("thermal-controls", c as *const _ as usize));
    let mut open = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(id))
        .unwrap_or(false);
    if ui.button("Thermal controls…").clicked() {
        open = true;
    }
    if open {
        egui::Window::new(format!("Thermal · {label}")).id(id).open(&mut open).default_width(710.).resizable(true).vscroll(true).show(ui.ctx(),|ui|{plot(ui,c,bus);crate::window_selector(ui,&c.window,setter);crate::latency_label_for(ui,bus,surprise_dsp::Kind::Thermal,c.settings().window);ui.horizontal(|ui|{egui::ComboBox::from_id_salt("thermal-presets").selected_text("Preset").show_ui(ui,|ui|{for(i,name)in thermal_dsp::PRESET_NAMES.iter().enumerate(){if ui.selectable_label(false,*name).clicked(){for(p,v)in c.floats().into_iter().zip(thermal_dsp::PRESETS[i].0){set(p,v as f32,setter);}}}});if ui.button("Reset motion").clicked(){c.forget();}});ui.separator();egui::Grid::new("thermal-parameters").num_columns(3).spacing(Vec2::new(18.,14.)).show(ui,|ui|{for (i,p)in c.floats().iter().enumerate(){ui.vertical(|ui|{ui.set_width(205.);ui.label(thermal_dsp::LABELS[i]);let mut value=p.unmodulated_normalized_value();let response=ui.add(egui::Slider::new(&mut value,0.0..=1.0).show_value(false));if response.changed(){set(p,p.preview_plain(value),setter);}ui.small(p.normalized_value_to_string(value,true));});if i%3==2{ui.end_row();}}});ui.separator();ui.label("Temperature blends Solid, Liquid, Gas and Plasma. Pressure favors condensation. Crystallization attracts partials to the lattice; viscosity slows motion; turbulence drives spectral movement.");ui.label("Ionization adds sum/difference sidebands in Plasma. Reset motion clears currents and thermal memory, retaining phase continuity. Bypass is latency-aligned.");let late=bus.underruns.load(Ordering::Relaxed);if late>0{ui.small(format!("Late processing blocks: {late}"));}});
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, open));
}
