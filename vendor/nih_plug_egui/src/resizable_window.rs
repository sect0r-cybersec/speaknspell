//! Resizable window wrapper for Egui editor.

use egui_baseview::egui::emath::GuiRounding;
use egui_baseview::egui::{InnerResponse, UiBuilder};

use crate::egui::{pos2, CentralPanel, Context, Id, Rect, Response, Sense, Ui, Vec2};
use crate::EguiState;

/// Adds a corner to the plugin window that can be dragged in order to resize it.
/// Resizing happens through plugin API, hence a custom implementation is needed.
pub struct ResizableWindow {
    id: Id,
    min_size: Vec2,
    aspect: Option<Vec2>,
}

impl ResizableWindow {
    pub fn new(id_source: impl std::hash::Hash) -> Self {
        Self {
            id: Id::new(id_source),
            min_size: Vec2::splat(16.0),
            aspect: None,
        }
    }

    /// Won't shrink to smaller than this
    #[inline]
    pub fn min_size(mut self, min_size: impl Into<Vec2>) -> Self {
        self.min_size = min_size.into();
        self
    }

    /// Speak n Spell addition: keep the window at the proportions of `size`. Dragging the corner
    /// moves along the diagonal, and a size off those proportions (for example one restored from
    /// an older project) is corrected.
    #[inline]
    pub fn keep_aspect(mut self, size: impl Into<Vec2>) -> Self {
        self.aspect = Some(size.into());
        self
    }

    /// The size on the locked diagonal closest to `size`, no smaller than `min_size`.
    fn constrain(&self, size: Vec2) -> Vec2 {
        match self.aspect {
            Some(a) => {
                // Project onto the diagonal, so the corner follows the pointer smoothly.
                let s = (size.dot(a) / a.dot(a))
                    .max(self.min_size.x / a.x)
                    .max(self.min_size.y / a.y);
                a * s
            }
            None => size.max(self.min_size),
        }
    }

    pub fn show<R>(
        self,
        context: &Context,
        egui_state: &EguiState,
        add_contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        CentralPanel::default().show(context, move |ui| {
            let ui_rect = ui.clip_rect();
            let mut content_ui =
                ui.new_child(UiBuilder::new().max_rect(ui_rect).layout(*ui.layout()));

            let ret = add_contents(&mut content_ui);

            let corner_size = Vec2::splat(ui.visuals().resize_corner_size);
            let corner_rect = Rect::from_min_size(ui_rect.max - corner_size, corner_size);

            let corner_response = ui.interact(corner_rect, self.id.with("corner"), Sense::drag());

            if let Some(pointer_pos) = corner_response.interact_pointer_pos() {
                let desired_size = self
                    .constrain(pointer_pos - ui_rect.min + 0.5 * corner_response.rect.size());

                if corner_response.dragged() {
                    egui_state.set_requested_size((
                        desired_size.x.round() as u32,
                        desired_size.y.round() as u32,
                    ));
                }
            } else if self.aspect.is_some() {
                let (w, h) = egui_state.size();
                let fixed = self.constrain(Vec2::new(w as f32, h as f32));
                let fixed = (fixed.x.round() as u32, fixed.y.round() as u32);
                // Allow a pixel of rounding before correcting. Try once per window opening (each
                // opening gets a new context), so a host that refuses isn't asked every frame.
                let tried = self.id.with("aspect-fixed");
                if (fixed.0.abs_diff(w) > 1 || fixed.1.abs_diff(h) > 1)
                    && !context.data(|d| d.get_temp::<bool>(tried).unwrap_or(false))
                {
                    context.data_mut(|d| d.insert_temp(tried, true));
                    egui_state.set_requested_size(fixed);
                }
            }

            paint_resize_corner(&content_ui, &corner_response);

            ret
        })
    }
}

pub fn paint_resize_corner(ui: &Ui, response: &Response) {
    let stroke = ui.style().interact(response).fg_stroke;

    let painter = ui.painter();
    let rect = response.rect.translate(-Vec2::splat(2.0)); // move away from the corner
    let cp = rect.max.round_to_pixels(painter.pixels_per_point());

    let mut w = 2.0;

    while w <= rect.width() && w <= rect.height() {
        painter.line_segment([pos2(cp.x - w, cp.y), pos2(cp.x, cp.y - w)], stroke);
        w += 4.0;
    }
}
