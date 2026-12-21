//! Native Temporal parameters, delay meters, and expanded controls.
use egui_baseview::egui::{self, Color32, Pos2, Rect, Vec2};
use nih_plug::prelude::*;
use surprise_dsp::{MeterBus, Settings};
#[derive(Params)]
pub struct TemporalControls {
    #[id = "temporal_window"]
    pub window: IntParam,
    #[id = "temporal_density"]
    pub density: FloatParam,
    #[id = "temporal_dispersion"]
    pub dispersion: FloatParam,
    #[id = "temporal_curvature"]
    pub curvature: FloatParam,
    #[id = "temporal_compression"]
    pub compression: FloatParam,
    #[id = "temporal_recombine"]
    pub recombine: FloatParam,
    #[id = "temporal_tide"]
    pub tide: FloatParam,
    #[id = "temporal_rate"]
    pub rate: FloatParam,
    #[id = "temporal_mix"]
    pub mix: FloatParam,
    #[id = "temporal_trim"]
    pub trim: FloatParam,
}
impl Default for TemporalControls {
    fn default() -> Self {
        let make = |i: usize| {
            let (min, max) = temporal_dsp::RANGES[i];
            let range = if i == 6 {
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
                temporal_dsp::LABELS[i],
                temporal_dsp::PRESETS[0].0[i] as f32,
                range,
            );
            match i {
                0 => p.with_unit(" s"),
                6 => p.with_unit(" Hz"),
                8 => p.with_unit(" dB"),
                _ => p,
            }
        };
        Self {
            window: crate::window_parameter(),
            density: make(0),
            dispersion: make(1),
            curvature: make(2),
            compression: make(3),
            recombine: make(4),
            tide: make(5),
            rate: make(6),
            mix: make(7),
            trim: make(8),
        }
    }
}
impl TemporalControls {
    pub fn floats(&self) -> [&FloatParam; 9] {
        [
            &self.density,
            &self.dispersion,
            &self.curvature,
            &self.compression,
            &self.recombine,
            &self.tide,
            &self.rate,
            &self.mix,
            &self.trim,
        ]
    }
    pub fn settings(&self) -> Settings {
        let mut settings = Settings::temporal(temporal_dsp::Params(
            self.floats().map(|p| p.value() as f64),
        ));
        settings.window = surprise_dsp::Window::from_index(self.window.value());
        settings
    }
}
fn set(p: &FloatParam, v: f32, setter: Option<&ParamSetter>) {
    if let Some(s) = setter {
        s.begin_set_parameter(p);
        s.set_parameter(p, v);
        s.end_set_parameter(p);
    }
}
pub fn plot(ui: &mut egui::Ui, _c: &TemporalControls, bus: &MeterBus) {
    ui.small("TRAVEL TIME · BASS → TREBLE");
    let width = ui.available_width().max(80.);
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 86.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 4., ui.visuals().extreme_bg_color);
    let m = bus.read();
    let unit = (width - 12.) / 16.;
    for i in 0..16 {
        let x = r.left() + 6. + i as f32 * unit;
        for (v, color, lo, hi) in [
            (m.input[i] / 1.5, Color32::from_rgb(110, 213, 240), 0., 0.60),
            (m.surprise[i], Color32::from_rgb(242, 182, 107), 0.66, 0.96),
        ] {
            let h = v.clamp(0., 1.) * (r.height() - 12.);
            p.rect_filled(
                Rect::from_min_max(
                    Pos2::new(x + lo * unit, r.bottom() - 6. - h),
                    Pos2::new(x + hi * unit, r.bottom() - 6.),
                ),
                0.,
                color,
            );
        }
    }
    ui.small(format!(
        "Spread {:.0} ms · Max {:.0} ms · Cyan: delay / Amber: energy",
        m.confidence * 1000.,
        m.lag * 1000.
    ));
}
pub fn details(ui:&mut egui::Ui,c:&TemporalControls,setter:Option<&ParamSetter>,label:&str,bus:&MeterBus){details_routed(ui,c,setter,label,bus,|_,_,_|{});}
pub fn details_routed(ui:&mut egui::Ui,c:&TemporalControls,setter:Option<&ParamSetter>,label:&str,bus:&MeterBus,mut route:impl FnMut(&egui::Ui,&egui::Response,usize)) {
    let id = ui.id().with(("temporal-controls", c as *const _ as usize));
    let mut open = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(id))
        .unwrap_or(false);
    if ui.button("Temporal controls…").clicked() {
        open = true;
    }
    if open {
        egui::Window::new(format!("Temporal · {label}")).id(id).open(&mut open).default_width(710.).resizable(true).vscroll(true).show(ui.ctx(),|ui|{plot(ui,c,bus);crate::window_selector(ui,&c.window,setter);crate::latency_label_for(ui,bus,surprise_dsp::Kind::Temporal,c.settings().window);ui.horizontal(|ui|{egui::ComboBox::from_id_salt("temporal-presets").selected_text("Preset").show_ui(ui,|ui|{for(i,name)in temporal_dsp::PRESET_NAMES.iter().enumerate(){if ui.selectable_label(false,*name).clicked(){for(p,v)in c.floats().into_iter().zip(temporal_dsp::PRESETS[i].0){set(p,v as f32,setter);}}}});if ui.button("Neutralize / flatten time field").clicked(){set(&c.dispersion,0.,setter);set(&c.tide,0.,setter);}});ui.separator();egui::Grid::new("temporal-parameters").num_columns(3).spacing(Vec2::new(18.,14.)).show(ui,|ui|{for(i,p)in c.floats().iter().enumerate(){ui.vertical(|ui|{ui.set_width(205.);ui.label(temporal_dsp::LABELS[i]);let mut v=p.unmodulated_normalized_value();let response=ui.add(egui::Slider::new(&mut v,0.0..=1.0).show_value(false));route(ui,&response,i);if response.changed(){set(p,p.preview_plain(v),setter);}ui.small(p.normalized_value_to_string(v,true));});if i%3==2{ui.end_row();}}});ui.separator();ui.label("Density sets maximum extra travel time. Positive dispersion makes bass late; negative makes treble late. Curvature bends the gradient; attack compression pulls bands together on transients.");ui.label("Recombination blends in the early wave. Turbulence ripples the delay field. Neutralize sets dispersion and turbulence to zero; moving delays glide continuously. Bypass retains fixed processing latency while omitting the wet travel time.");let late=bus.underruns.load(std::sync::atomic::Ordering::Relaxed);if late>0{ui.small(format!("Late processing blocks: {late}"));}});
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, open));
}
