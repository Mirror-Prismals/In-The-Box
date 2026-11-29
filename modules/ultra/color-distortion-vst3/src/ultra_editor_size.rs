use egui_baseview::egui::{self, Color32, RichText, Stroke, ViewportCommand};
use nih_plug::prelude::GuiContext;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const CANVAS: (u32, u32) = (1440, 980);
const MIN_SCALE: f32 = 0.5;
const FIT_MARGIN: (f32, f32) = (32.0, 56.0);

fn scale_inside(width: f32, height: f32) -> f32 {
    (width / CANVAS.0 as f32)
        .min(height / CANVAS.1 as f32)
        .min(1.0)
}

fn scaled_size(scale: f32) -> (u32, u32) {
    (
        (CANVAS.0 as f32 * scale).round() as u32,
        (CANVAS.1 as f32 * scale).round() as u32,
    )
}

fn fit_screen_bounds(width: f32, height: f32) -> (u32, u32) {
    EditorSize::constrain(
        (width - FIT_MARGIN.0).floor() as u32,
        (height - FIT_MARGIN.1).floor() as u32,
    )
}

fn fit_screen() -> (u32, u32) {
    #[cfg(target_os = "macos")]
    {
        use cocoa::{
            appkit::NSScreen,
            base::{nil, BOOL, YES},
        };
        use objc::{class, msg_send, sel, sel_impl};
        // Scanners can instantiate the controller off the AppKit thread.
        let screen_size = unsafe {
            let on_main_thread: BOOL = msg_send![class!(NSThread), isMainThread];
            if on_main_thread == YES {
                let screen = NSScreen::mainScreen(nil);
                if screen != nil {
                    let frame = NSScreen::visibleFrame(screen);
                    Some((frame.size.width as f32, frame.size.height as f32))
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some((width, height)) = screen_size {
            return fit_screen_bounds(width, height);
        }
    }
    fit_screen_bounds(1280.0, 860.0)
}

fn pack((width, height): (u32, u32)) -> u64 {
    (u64::from(width) << 32) | u64::from(height)
}

fn load(size: &AtomicU64) -> Option<(u32, u32)> {
    let bits = size.load(Ordering::Acquire);
    (bits != 0).then(|| ((bits >> 32) as u32, bits as u32))
}

#[derive(Default)]
pub(crate) struct EditorSize {
    current: AtomicU64,
    requested: AtomicU64,
}

impl EditorSize {
    pub(crate) fn size(&self) -> (u32, u32) {
        load(&self.current).unwrap_or_else(fit_screen)
    }

    pub(crate) fn requested(&self) -> (u32, u32) {
        load(&self.requested).unwrap_or_else(|| self.size())
    }

    pub(crate) fn constrain(width: u32, height: u32) -> (u32, u32) {
        let (min_width, min_height) = scaled_size(MIN_SCALE);
        let width = width.clamp(min_width, CANVAS.0);
        let height = height.clamp(min_height, CANVAS.1);
        // Keep the limiting axis exact. Round the other axis up so repeat
        // VST3 size-constraint calls return the same rectangle.
        if width * CANVAS.1 <= height * CANVAS.0 {
            (width, (width * CANVAS.1).div_ceil(CANVAS.0))
        } else {
            ((height * CANVAS.0).div_ceil(CANVAS.1), height)
        }
    }

    pub(crate) fn accept(&self, width: u32, height: u32) -> bool {
        let minimum = scaled_size(MIN_SCALE);
        if width < minimum.0 || height < minimum.1 {
            return false;
        }
        self.current.store(pack((width, height)), Ordering::Release);
        true
    }

    pub(crate) fn close(&self) {
        self.current.store(0, Ordering::Release);
        self.requested.store(0, Ordering::Release);
    }

    fn propose(&self, target: (u32, u32), gui: &dyn GuiContext) {
        self.requested.store(pack(target), Ordering::Release);
        gui.request_resize();
        self.requested.store(0, Ordering::Release);
    }
}

/// Editor-thread state for the native child view and the visual zoom.
pub(crate) struct ViewportSize {
    embedded: (u32, u32),
    fallback_scale: Option<f32>,
}

impl ViewportSize {
    pub(crate) fn new(embedded: (u32, u32)) -> Self {
        Self {
            embedded,
            fallback_scale: None,
        }
    }

    pub(crate) fn scale(&self) -> f32 {
        let fit = scale_inside(self.embedded.0 as f32, self.embedded.1 as f32);
        self.fallback_scale.unwrap_or(fit).min(fit)
    }

    pub(crate) fn update(&mut self, ctx: &egui::Context, size: &EditorSize, gui: &dyn GuiContext) {
        egui::Area::new(egui::Id::new("ultra_editor_size"))
            .fixed_pos(egui::pos2(815.0, 13.0))
            .movable(false)
            .show(ctx, |ui| {
                let brass = Color32::from_rgb(211, 168, 101);
                let ink = Color32::from_rgb(231, 222, 205);
                let inset = Color32::from_rgb(24, 24, 21);
                let visuals = ui.visuals_mut();
                visuals.override_text_color = Some(ink);
                visuals.popup_shadow = egui::Shadow::NONE;
                visuals.window_fill = inset;
                visuals.widgets.inactive.bg_fill = inset;
                visuals.widgets.inactive.weak_bg_fill = inset;
                visuals.widgets.inactive.bg_stroke =
                    Stroke::new(1.0, Color32::from_rgb(83, 68, 49));
                let mut selection = None;
                egui::ComboBox::from_id_salt("ultra_size_choices")
                    .width(152.0)
                    .selected_text(
                        RichText::new(format!("SIZE   {:.0}%", self.scale() * 100.0)).color(brass),
                    )
                    .show_ui(ui, |ui| {
                        if ui.button("Fit Screen").clicked() {
                            selection = Some(fit_screen());
                        }
                        ui.separator();
                        for (label, scale) in [
                            ("60%", 0.6),
                            ("70%", 0.7),
                            ("80%", 0.8),
                            ("90%", 0.9),
                            ("100%", 1.0),
                        ] {
                            if ui.button(label).clicked() {
                                selection = Some(scaled_size(scale));
                            }
                        }
                        if selection.is_some() {
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_text("Resize the editor or fit it to the screen.");
                if let Some(target) = selection {
                    if size.size() != target {
                        size.propose(target, gui);
                    }
                    // Hosts can decline the outer-window resize. A shrink still fits the
                    // controls inside that host window using visual zoom alone.
                    self.fallback_scale = (size.size() != target)
                        .then(|| scale_inside(target.0 as f32, target.1 as f32));
                }
            });
        let committed = size.size();
        if self.embedded != committed {
            self.embedded = committed;
            self.fallback_scale = None;
            let current_zoom = ctx.zoom_factor();
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(
                committed.0 as f32 / current_zoom,
                committed.1 as f32 / current_zoom,
            )));
        }
        let zoom = self.scale();
        if ctx.zoom_factor() != zoom {
            ctx.options_mut(|options| options.zoom_factor = zoom);
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_laptop_and_retains_full_size_on_large_displays() {
        let (width, height) = fit_screen_bounds(1512.0, 908.0);
        assert!(width <= 1480 && height <= 852);
        let zoom = ViewportSize::new((width, height)).scale();
        assert!(CANVAS.0 as f32 * zoom <= width as f32);
        assert!(CANVAS.1 as f32 * zoom <= height as f32);
        assert_eq!(fit_screen_bounds(1920.0, 1080.0), CANVAS);
        assert_eq!(EditorSize::constrain(1008, 686), (1008, 686));
        assert_eq!(EditorSize::constrain(200, 200), (720, 490));
        let constrained = EditorSize::constrain(729, 496);
        assert_eq!(
            EditorSize::constrain(constrained.0, constrained.1),
            constrained
        );
    }

    #[test]
    fn proposed_size_is_distinct_from_accepted_size() {
        let size = EditorSize::default();
        assert!(size.accept(1008, 686));
        size.requested.store(pack((864, 588)), Ordering::Release);
        assert_eq!(size.size(), (1008, 686));
        assert_eq!(size.requested(), (864, 588));
        assert!(!size.accept(600, 400));
        assert_eq!(size.size(), (1008, 686));
    }
}
