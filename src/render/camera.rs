use super::*;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub center: Pos2,
    pub viewport: Rect,
    /// Logical points per world unit (physical zoom divided by pixels/point).
    pub scale: f32,
}
impl Camera {
    pub fn new(center: [f32; 2], viewport: Rect, zoom: f32, pixels_per_point: f32) -> Self {
        let zoom = if zoom.is_finite() {
            zoom.clamp(0.25, 2.)
        } else {
            1.
        };
        let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0. {
            pixels_per_point
        } else {
            1.
        };
        Self {
            center: egui::pos2(center[0], center[1]),
            viewport,
            scale: zoom / ppp,
        }
    }
    pub fn screen(self, point: Pos2) -> Pos2 {
        self.viewport.center() + (point - self.center) * self.scale
    }
    pub fn world(self, point: Pos2) -> Pos2 {
        self.center + (point - self.viewport.center()) / self.scale
    }
    pub fn world_rect(self) -> Rect {
        Rect::from_min_max(self.world(self.viewport.min), self.world(self.viewport.max))
    }
    pub fn rect(self, rect: Rect) -> Rect {
        Rect::from_min_max(self.screen(rect.min), self.screen(rect.max))
    }
    pub fn visible_circle(self, center: Pos2, radius: f32) -> bool {
        center.x.is_finite()
            && center.y.is_finite()
            && radius.is_finite()
            && radius >= 0.
            && self
                .world_rect()
                .intersects(Rect::from_center_size(center, Vec2::splat(radius * 2.)))
    }
}
