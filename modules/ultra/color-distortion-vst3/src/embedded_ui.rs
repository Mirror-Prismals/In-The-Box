//! Parent-scoped Ultra panel for a rack slot. The host owns the DSP and all
//! persistent parameters; this value owns only editor interaction and textures.

use crate::{
    editor::{self, UltraUiState},
    ultra::UltraDisplay,
    ultra_editor_size::CANVAS,
    EmbeddedUltra, UltraControls,
};
use egui_baseview::egui::{self, Color32, Pos2, Rect, Vec2};
use nih_plug::prelude::*;
use std::{
    collections::BTreeMap,
    sync::{atomic::Ordering, Arc},
};

pub struct EmbeddedUltraPanel {
    state: UltraUiState,
    controls: Arc<UltraControls>,
    display: Arc<UltraDisplay>,
}

impl EmbeddedUltraPanel {
    pub const CANVAS_SIZE: [f32; 2] = [CANVAS.0 as f32, CANVAS.1 as f32];

    pub fn new(controls: Arc<UltraControls>, display: Arc<UltraDisplay>) -> Self {
        Self {
            state: UltraUiState::default(),
            controls,
            display,
        }
    }

    pub fn clear_instance_ui(&self,ctx:&egui::Context){crate::mod_drag::Routing::new(&self.controls, &self.display,None).clear_instance(ctx);}

    #[cfg(feature="rack-preview")]
    pub fn plate_id(&self)->Option<egui::TextureId>{
        let view=&self.state.states[self.state.selected];
        if view.firmware_ui.open {return None;}
        view.texture.as_ref().map(|t|t.id())
    }

    pub fn preferred_size(&self) -> [f32; 2] {
        Self::CANVAS_SIZE
    }

    pub fn hide(&self) {
        for display in &self.display.engines {
            display.open.store(false, Ordering::Relaxed);
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        host: Option<&Arc<dyn GuiContext>>,
        prefix: &'static str,
    ) {
        let gui = host.map(|host| SlotContext {
            host: host.clone(),
            prefix,
        });
        let setter = gui.as_ref().map(|gui| ParamSetter::new(gui));
        let routing = crate::mod_drag::Routing::new(&self.controls, &self.display, setter.as_ref());
        let [width, height] = self.preferred_size();
        ui.set_min_size(Vec2::new(width, height));
        let index =
            editor::prepare_ultra_oscillator(&mut self.state, &self.controls, &self.display);
        let controls = &self.controls.oscillators[index].engine;
        let view = &mut self.state.states[index];
        if view.firmware_ui.open {
            ui.painter().rect_filled(
                Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height)),
                0.,
                Color32::from_rgb(18, 23, 26),
            );
            crate::firmware_ui::workspace_in(ui, &mut view.firmware_ui, controls, setter.as_ref());
            crate::firmware_ui::toolbar_in(ui, &mut view.firmware_ui, controls, setter.as_ref());
            ui.ctx().request_repaint();
            return;
        }

        crate::ui::draw_panel_in(
            ui,
            view,
            controls,
            &self.display.engines[index],
            setter.as_ref(),
            Some((&routing, index)),
        );
        crate::firmware_ui::toolbar_in(ui, &mut view.firmware_ui, controls, setter.as_ref());
        editor::commit_ultra_trigger(&mut self.state, &self.controls, setter.as_ref(), index);
        if !self.state.states[index].firmware_ui.open {
            crate::ultra_ui::draw_in(
                ui,
                &self.controls,
                &self.display,
                setter.as_ref(),
                &mut self.state.selected,
            );
            self.state.browser.draw_in(
                ui,
                &self.controls,
                gui.as_ref().map(|gui| gui as &dyn GuiContext),
            );
        }
    }
}

impl Drop for EmbeddedUltraPanel {
    fn drop(&mut self) {
        self.hide();
    }
}

struct SlotContext {
    host: Arc<dyn GuiContext>,
    prefix: &'static str,
}

impl GuiContext for SlotContext {
    fn plugin_api(&self) -> PluginApi {
        self.host.plugin_api()
    }

    fn request_resize(&self) -> bool {
        false // The rack controls its overall viewport.
    }

    unsafe fn raw_begin_set_parameter(&self, parameter: ParamPtr) {
        self.host.raw_begin_set_parameter(parameter);
    }

    unsafe fn raw_set_parameter_normalized(&self, parameter: ParamPtr, value: f32) {
        self.host.raw_set_parameter_normalized(parameter, value);
    }

    unsafe fn raw_end_set_parameter(&self, parameter: ParamPtr) {
        self.host.raw_end_set_parameter(parameter);
    }

    fn get_state(&self) -> PluginState {
        let parent = self.host.get_state();
        PluginState {
            version: env!("CARGO_PKG_VERSION").into(),
            params: slot_values(parent.params, self.prefix),
            fields: slot_values(parent.fields, self.prefix),
        }
    }

    fn set_state(&self, mut state: PluginState) {
        EmbeddedUltra::filter_state(&mut state);
        let mut parent = self.host.get_state();
        merge_slot(&mut parent.params, state.params, self.prefix);
        merge_slot(&mut parent.fields, state.fields, self.prefix);
        self.host.set_state(parent);
    }
}

fn slot_values<T>(values: BTreeMap<String, T>, prefix: &str) -> BTreeMap<String, T> {
    values
        .into_iter()
        .filter_map(|(id, value)| Some((id.strip_prefix(prefix)?.to_owned(), value)))
        .collect()
}

fn merge_slot<T>(parent: &mut BTreeMap<String, T>, values: BTreeMap<String, T>, prefix: &str) {
    for (id, value) in values {
        if let Some(destination) = parent.get_mut(&format!("{prefix}{id}")) {
            *destination = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug::wrapper::state::ParamValue;
    use std::sync::Mutex;

    struct Host(Mutex<PluginState>);

    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            false
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, _: f32) {}
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {}
        fn get_state(&self) -> PluginState {
            self.0.lock().unwrap().clone()
        }
        fn set_state(&self, state: PluginState) {
            *self.0.lock().unwrap() = state;
        }
    }

    #[test]
    fn rack_preset_recall_updates_only_the_selected_ultra_slot() {
        let host = Arc::new(Host(Mutex::new(PluginState {
            version: "rack-version".into(),
            params: BTreeMap::from([
                ("u1_master".into(), ParamValue::F32(0.25)),
                ("u2_master".into(), ParamValue::F32(0.75)),
                ("load2".into(), ParamValue::Bool(true)),
            ]),
            fields: BTreeMap::from([
                ("u1_ultra_preset_name".into(), "\"First\"".into()),
                ("u2_ultra_preset_name".into(), "\"Second\"".into()),
            ]),
        })));
        let panel = SlotContext {
            host: host.clone(),
            prefix: "u2_",
        };
        let mut preset = panel.get_state();
        assert_eq!(preset.params.len(), 1);
        assert_eq!(preset.fields.len(), 1);
        preset.params.insert("master".into(), ParamValue::F32(0.5));
        preset
            .params
            .insert("load2".into(), ParamValue::Bool(false));
        preset
            .fields
            .insert("ultra_preset_name".into(), "\"Recalled\"".into());
        panel.set_state(preset);

        let rack = host.get_state();
        assert!(matches!(rack.params["u1_master"], ParamValue::F32(0.25)));
        assert!(matches!(rack.params["u2_master"], ParamValue::F32(0.5)));
        assert!(matches!(rack.params["load2"], ParamValue::Bool(true)));
        assert_eq!(rack.fields["u1_ultra_preset_name"], "\"First\"");
        assert_eq!(rack.fields["u2_ultra_preset_name"], "\"Recalled\"");
        assert_eq!(rack.version, "rack-version");
    }
}
