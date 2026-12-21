//! Keyed, module-scoped user presets. Loading cannot overwrite another insert.
use egui_baseview::egui;
use nih_plug::prelude::*;
use std::{collections::BTreeMap, path::PathBuf};
#[derive(Clone, Default)]
struct Browser {
    open: bool,
    name: String,
    error: String,
}
fn directory() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Library/Application Support/Mirror Prismals/Real Summer/Presets")
}
fn valid_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 120
        && !s
            .chars()
            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
        && !matches!(s, "." | "..")
}
fn validate(bytes: &[u8]) -> Result<BTreeMap<String, f32>, String> {
    if bytes.len() > 1024 * 1024 {
        return Err("Preset is too large".into());
    }
    let json: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if json["format"] != "real-summer" || json["version"] != 1 {
        return Err("Choose a Real Summer preset".into());
    }
    let p: BTreeMap<String, f32> =
        serde_json::from_value(json["parameters"].clone()).map_err(|e| e.to_string())?;
    if p.values()
        .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
    {
        return Err("Preset contains invalid parameter values".into());
    }
    Ok(p)
}
fn browser_id(c: &impl Params) -> egui::Id {
    egui::Id::new(("summer-module-presets", c as *const _ as usize))
}
pub fn current(ctx: &egui::Context, c: &impl Params) -> String {
    let state = ctx
        .data(|d| d.get_temp::<Browser>(browser_id(c)))
        .unwrap_or_default();
    if state.name.is_empty() {
        "INITIAL".into()
    } else {
        state.name
    }
}
pub fn draw(
    ui: &mut egui::Ui,
    c: &impl Params,
    host: Option<&std::sync::Arc<dyn GuiContext>>,
    clicked: bool,
) {
    let id = browser_id(c);
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<Browser>(id))
        .unwrap_or_default();
    if clicked && host.is_some() {
        state.open = true;
    }
    if !state.open {
        return;
    }
    let width = (ui.ctx().content_rect().width() - 96.).clamp(300., 800.);
    let mut close = false;
    let response=egui::Modal::new(id).backdrop_color(egui::Color32::from_black_alpha(175)).frame(egui::Frame::new().fill(egui::Color32::from_gray(42)).stroke(egui::Stroke::new(1.,egui::Color32::from_gray(117))).corner_radius(8.).inner_margin(20.)).show(ui.ctx(),|ui|{
  ui.visuals_mut().override_text_color=Some(egui::Color32::from_gray(232));
  ui.visuals_mut().selection.bg_fill=egui::Color32::from_gray(100);
  ui.visuals_mut().widgets.inactive.bg_fill=egui::Color32::from_gray(58);
  ui.visuals_mut().widgets.hovered.bg_fill=egui::Color32::from_gray(82);
  let (bounds,_)=ui.allocate_exact_size(egui::vec2(width,430.),egui::Sense::hover());
  let rect=|x:f32,y:f32,w:f32,h:f32|egui::Rect::from_min_size(bounds.min+egui::vec2(x,y),egui::vec2(w,h));
  let ink=egui::Color32::from_gray(232);let inset=egui::Color32::from_gray(28);
  ui.painter().text(bounds.min+egui::vec2(0.,12.),egui::Align2::LEFT_TOP,"REAL SUMMER",egui::FontId::proportional(21.),ink);
  ui.painter().text(bounds.min+egui::vec2(185.,19.),egui::Align2::LEFT_TOP,"/ PRESETS",egui::FontId::proportional(12.),ink);
  if ui.put(rect(width-70.,8.,70.,28.),egui::Button::new("Close")).clicked(){close=true;}
  let navigation=rect(0.,54.,150.,280.);ui.painter().rect_filled(navigation,4.,inset);
  ui.painter().text(navigation.min+egui::vec2(14.,15.),egui::Align2::LEFT_TOP,"LIBRARY",egui::FontId::proportional(12.),ink);
  ui.put(rect(12.,94.,126.,30.),egui::Button::new("User").selected(true));
  if ui.put(rect(12.,270.,126.,32.),egui::Button::new("Initialize")).clicked(){if let Some(host)=host{for(_,p,_)in c.param_map(){unsafe{host.raw_begin_set_parameter(p);host.raw_set_parameter_normalized(p,p.default_normalized_value());host.raw_end_set_parameter(p);}}state.name.clear();state.error.clear();}}
  let list=rect(170.,54.,width-170.,280.);ui.painter().rect_filled(list,4.,inset);
  let mut child=ui.new_child(egui::UiBuilder::new().id_salt("summer-preset-list").max_rect(list.shrink(12.)));
  child.set_clip_rect(list.shrink(4.));child.visuals_mut().override_text_color=Some(ink);
  egui::ScrollArea::vertical().max_height(256.).show(&mut child,|ui|{
   let mut files=std::fs::read_dir(directory()).into_iter().flatten().filter_map(Result::ok).map(|e|e.path()).filter(|p|p.extension().is_some_and(|e|e=="json")).collect::<Vec<_>>();files.sort();
   if files.is_empty(){ui.label("No user presets yet.");ui.weak("Save your current settings below.");}
   for path in files{let name=path.file_stem().unwrap_or_default().to_string_lossy();if ui.add(egui::Button::new(name.as_ref()).selected(state.name==name).min_size(egui::vec2((width-210.).max(70.),34.))).clicked(){
    let result=(||{let values=validate(&std::fs::read(&path).map_err(|e|e.to_string())?)?;let params=c.param_map();if values.keys().any(|id|!params.iter().any(|(key,_,_)|key==id)){return Err("Preset has unknown Real Summer controls".into());}if let Some(host)=host{for(id,p,_)in params{let v=values.get(&id).copied().unwrap_or_else(||unsafe{p.default_normalized_value()});unsafe{host.raw_begin_set_parameter(p);host.raw_set_parameter_normalized(p,v);host.raw_end_set_parameter(p);}}}Ok(())})();state.error=result.err().unwrap_or_default();if state.error.is_empty(){state.name=name.into();}
   }}
  });
  ui.painter().text(bounds.min+egui::vec2(0.,354.),egui::Align2::LEFT_TOP,"SAVE CURRENT SETTINGS",egui::FontId::proportional(12.),ink);
  ui.put(rect(0.,378.,width-160.,30.),egui::TextEdit::singleline(&mut state.name).hint_text("Preset name"));
  let name=state.name.trim();let path=directory().join(format!("{name}.json"));
  let response=ui.put(rect(width-148.,378.,148.,30.),egui::Button::new("Save new preset").sense(if host.is_some()&&valid_name(name)&&!path.exists(){egui::Sense::click()}else{egui::Sense::hover()}));
  if response.clicked(){let result=(||{std::fs::create_dir_all(directory()).map_err(|e|e.to_string())?;let params:BTreeMap<_,_>=c.param_map().into_iter().map(|(id,p,_)|(id,unsafe{p.unmodulated_normalized_value()})).collect();let bytes=serde_json::to_vec_pretty(&serde_json::json!({"format":"real-summer","version":1,"parameters":params})).map_err(|e|e.to_string())?;use std::io::Write;let mut file=std::fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e|e.to_string())?;file.write_all(&bytes).map_err(|e|e.to_string())?;file.sync_all().map_err(|e|e.to_string())?;Ok::<_,String>(())})();state.error=result.err().unwrap_or_default();}
  if !state.error.is_empty(){ui.painter().text(bounds.min+egui::vec2(0.,415.),egui::Align2::LEFT_TOP,&state.error,egui::FontId::proportional(11.),egui::Color32::LIGHT_RED);}
 });
    if response.should_close() || close {
        state.open = false;
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_other_modules_and_invalid_values() {
        assert!(validate(br#"{"format":"starried","version":1,"parameters":{}}"#).is_err());
        assert!(
            validate(br#"{"format":"real-summer","version":1,"parameters":{"mix":2.0}}"#).is_err()
        );
        assert!(
            validate(br#"{"format":"real-summer","version":1,"parameters":{"mix":0.5}}"#).is_ok()
        );
        assert!(!valid_name("../name"));
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    struct Host;
    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            false
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, p: ParamPtr, v: f32) {
            p.set_normalized_value(v);
        }
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
        fn get_state(&self) -> PluginState {
            unimplemented!()
        }
        fn set_state(&self, _: PluginState) {
            unimplemented!()
        }
    }
    #[test]
    fn preset_browser_keeps_title_and_save_controls_inside_the_window() {
        for size in [egui::vec2(1040., 780.), egui::vec2(720., 600.)] {
            let ctx = egui::Context::default();
            let controls = crate::real_summer::RealSummerControls::default();
            let host: std::sync::Arc<dyn GuiContext> = std::sync::Arc::new(Host);
            for frame in 0..3 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        time: Some(frame as f64 * 0.05),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| draw(ui, &controls, Some(&host), frame == 0));
                    },
                );
                if frame == 2 {
                    let mut title = false;
                    let mut save = false;
                    for clipped in out.shapes {
                        if let egui::Shape::Text(text) = clipped.shape {
                            let value = text.galley.text();
                            if value == "REAL SUMMER" || value == "SAVE CURRENT SETTINGS" {
                                assert!(
                                    text.pos.x >= 0.
                                        && text.pos.y >= 0.
                                        && text.pos.y + text.galley.size().y <= size.y,
                                    "preset browser overflowed: {value} at {:?}",
                                    text.pos
                                );
                                title |= value == "REAL SUMMER";
                                save |= value == "SAVE CURRENT SETTINGS";
                            }
                        }
                    }
                    assert!(title && save, "browser controls were not visible");
                }
            }
        }
    }
}
