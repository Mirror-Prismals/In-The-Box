use crate::{ui, Controls, DisplayState};
use baseview::{Size, WindowHandle, WindowOpenOptions, WindowScalePolicy};
use egui_baseview::EguiWindow;
use nih_plug::prelude::*;
use std::{
    any::Any,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};

pub struct TrackEditor {
    controls: Arc<Controls>,
    display: Arc<DisplayState>,
    scale: AtomicU32,
    instrument: bool,
}

impl TrackEditor {
    pub fn new(controls: Arc<Controls>, display: Arc<DisplayState>) -> Self {
        Self {
            controls,
            display,
            scale: AtomicU32::new(0),
            instrument: false,
        }
    }
}

impl Editor for TrackEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        let instrument = self.instrument;
        let controls = self.controls.clone();
        let display = self.display.clone();
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let window = EguiWindow::open_parented(
            &parent,
            WindowOpenOptions {
                title: "Hyacinth".into(),
                size: Size::new(1100.0, 760.0),
                scale: if scale > 0.0 {
                    WindowScalePolicy::ScaleFactor(scale as f64)
                } else {
                    WindowScalePolicy::SystemScaleFactor
                },
            },
            Default::default(),
            ui::UiState::default(),
            |_, _, _| {},
            move |ctx, _, state| {
                ui::draw(
                    ctx,
                    state,
                    &controls,
                    &display,
                    &ParamSetter::new(context.as_ref()),
                    instrument,
                );
            },
        );
        self.display.open.store(true, Ordering::Release);
        Box::new(EditorHandle {
            window,
            display: self.display.clone(),
        })
    }
    fn size(&self) -> (u32, u32) {
        (1100, 760)
    }
    fn set_scale_factor(&self, factor: f32) -> bool {
        if self.display.open.load(Ordering::Acquire) || !factor.is_finite() || factor <= 0.0 {
            return false;
        }
        self.scale.store(factor.to_bits(), Ordering::Relaxed);
        true
    }
    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn param_values_changed(&self) {}
}

struct EditorHandle {
    window: WindowHandle,
    display: Arc<DisplayState>,
}
// NIH-plug requires a Send-erased handle. Window operations and destruction are
// performed by the host's GUI lifecycle on the main thread (as in its baseview adapter).
unsafe impl Send for EditorHandle {}
impl Drop for EditorHandle {
    fn drop(&mut self) {
        self.display.open.store(false, Ordering::Release);
        self.window.close();
    }
}
