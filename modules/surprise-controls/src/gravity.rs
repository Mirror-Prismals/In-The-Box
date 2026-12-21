//! Native Gravity parameters and expanded control panel.
use egui_baseview::egui::{self, Color32, Pos2, Rect, Vec2};
use nih_plug::prelude::*;
use surprise_dsp::{MeterBus, Settings};
#[derive(Params)]
pub struct GravityControls {
    #[id = "gravity_window"]
    pub window: IntParam,
    #[id = "gravity_center"]
    pub center: FloatParam,
    #[id = "gravity_amount"]
    pub gravity: FloatParam,
    #[id = "gravity_horizon"]
    pub horizon: FloatParam,
    #[id = "gravity_inertia"]
    pub inertia: FloatParam,
    #[id = "gravity_mass"]
    pub mass: FloatParam,
    #[id = "gravity_attack"]
    pub attack: FloatParam,
    #[id = "gravity_mix"]
    pub mix: FloatParam,
    #[id = "gravity_trim"]
    pub trim: FloatParam,
}
impl Default for GravityControls {
    fn default() -> Self {
        let make = |i: usize| {
            let (min, max) = gravity_dsp::RANGES[i];
            let range = if i == 0 || i == 3 {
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
                gravity_dsp::LABELS[i],
                gravity_dsp::PRESETS[1].0[i] as f32,
                range,
            );
            match i {
                0 => p.with_unit(" Hz"),
                2 => p.with_unit(" oct"),
                3 => p.with_unit(" s"),
                7 => p.with_unit(" dB"),
                _ => p,
            }
        };
        Self {
            window: crate::window_parameter(),
            center: make(0),
            gravity: make(1),
            horizon: make(2),
            inertia: make(3),
            mass: make(4),
            attack: make(5),
            mix: make(6),
            trim: make(7),
        }
    }
}
impl GravityControls {
    pub fn floats(&self) -> [&FloatParam; 8] {
        [
            &self.center,
            &self.gravity,
            &self.horizon,
            &self.inertia,
            &self.mass,
            &self.attack,
            &self.mix,
            &self.trim,
        ]
    }
    pub fn settings(&self) -> Settings {
        let mut settings =
            Settings::gravity(gravity_dsp::Params(self.floats().map(|p| p.value() as f64)));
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
pub fn plot(ui: &mut egui::Ui, _c: &GravityControls, bus: &MeterBus) {
    let width = ui.available_width().max(80.);
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, 86.), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 4., ui.visuals().extreme_bg_color);
    let meter = bus.read();
    let unit = (width - 12.) / 16.;
    for i in 0..16 {
        let x = r.left() + 6. + i as f32 * unit;
        for (v, color, offset) in [
            (meter.input[i], Color32::from_rgb(183, 162, 255), 0.),
            (meter.surprise[i], Color32::from_rgb(86, 218, 205), 0.48),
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
        "Bend {:.2} oct · center {:.0} Hz",
        meter.confidence, meter.lag
    ));
}
pub fn details(ui:&mut egui::Ui,c:&GravityControls,setter:Option<&ParamSetter>,label:&str,bus:&MeterBus){details_routed(ui,c,setter,label,bus,|_,_,_|{});}
pub fn details_routed(ui:&mut egui::Ui,c:&GravityControls,setter:Option<&ParamSetter>,label:&str,bus:&MeterBus,mut route:impl FnMut(&egui::Ui,&egui::Response,usize)) {
    let id = ui.id().with(("gravity-controls", c as *const _ as usize));
    let mut open = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(id))
        .unwrap_or(false);
    if ui.button("Gravity controls…").clicked() {
        open = true;
    }
    if open {
        egui::Window::new(format!("Gravity · {label}")).id(id).open(&mut open).default_width(710.).resizable(true).vscroll(true).show(ui.ctx(),|ui|{plot(ui,c,bus);crate::window_selector(ui,&c.window,setter);crate::latency_label_for(ui,bus,surprise_dsp::Kind::Gravity,c.settings().window);ui.horizontal(|ui|{egui::ComboBox::from_id_salt("gravity-presets").selected_text("Preset").show_ui(ui,|ui|{for(i,name)in gravity_dsp::PRESET_NAMES.iter().enumerate(){if ui.selectable_label(false,*name).clicked(){for(p,v)in c.floats().into_iter().zip(gravity_dsp::PRESETS[i].0){set(p,v as f32,setter);}}}});if ui.button("Zero gravity / release field").clicked(){set(&c.gravity,0.,setter);}});ui.separator();egui::Grid::new("gravity-parameters").num_columns(3).spacing(Vec2::new(18.,14.)).show(ui,|ui|{for(i,p)in c.floats().iter().enumerate(){ui.vertical(|ui|{ui.set_width(205.);ui.label(gravity_dsp::LABELS[i]);let mut value=p.unmodulated_normalized_value();let response=ui.add(egui::Slider::new(&mut value,0.0..=1.0).show_value(false));route(ui,&response,i);if response.changed(){set(p,p.preview_plain(value),setter);}ui.small(p.normalized_value_to_string(value,true));});if i%3==2{ui.end_row();}}});ui.separator();ui.label("Positive gravity attracts partials to the center; negative gravity repels. The event horizon is a soft radius in octaves. Inertia delays motion; spectral mass makes strong partials harder and slower to move.");ui.label("Preserve transients blends original attacks back in. Zero gravity releases the field gradually through its existing inertia. Bypass is latency-aligned.");let late=bus.underruns.load(std::sync::atomic::Ordering::Relaxed);if late>0{ui.small(format!("Late processing blocks: {late}"));}});
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, open));
}
