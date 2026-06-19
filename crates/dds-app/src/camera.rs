//! 2-D camera mapping world (canvas) coordinates to screen space and back.

use dds_core::{Network, Vec2};
use egui::{Pos2, Rect};

#[derive(Clone, Debug)]
pub struct Camera {
    /// World point shown at the centre of the viewport.
    pub center: Vec2,
    /// Screen pixels per world unit.
    pub scale: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            center: Vec2::new(500.0, 250.0),
            scale: 1.0,
        }
    }
}

impl Camera {
    pub fn to_screen(&self, rect: Rect, w: Vec2) -> Pos2 {
        let c = rect.center();
        Pos2::new(
            c.x + (w.x as f32 - self.center.x as f32) * self.scale,
            c.y + (w.y as f32 - self.center.y as f32) * self.scale,
        )
    }

    pub fn to_world(&self, rect: Rect, s: Pos2) -> Vec2 {
        let c = rect.center();
        Vec2::new(
            ((s.x - c.x) / self.scale + self.center.x as f32) as f64,
            ((s.y - c.y) / self.scale + self.center.y as f32) as f64,
        )
    }

    /// Pan by a screen-space delta (e.g. a drag).
    pub fn pan_screen(&mut self, delta: egui::Vec2) {
        self.center.x -= (delta.x / self.scale) as f64;
        self.center.y -= (delta.y / self.scale) as f64;
    }

    /// Zoom around a screen anchor (keeps the world point under the cursor fixed).
    pub fn zoom_around(&mut self, rect: Rect, anchor: Pos2, factor: f32) {
        let before = self.to_world(rect, anchor);
        self.scale = (self.scale * factor).clamp(0.05, 40.0);
        let after = self.to_world(rect, anchor);
        self.center.x += before.x - after.x;
        self.center.y += before.y - after.y;
    }

    /// Fit the whole network into `rect` with a margin.
    pub fn fit(&mut self, rect: Rect, network: &Network) {
        let (min, max) = network_bounds(network);
        self.center = Vec2::new((min.x + max.x) * 0.5, (min.y + max.y) * 0.5);
        let w = (max.x - min.x).max(1.0) as f32;
        let h = (max.y - min.y).max(1.0) as f32;
        let margin = 0.85;
        let sx = rect.width() * margin / w;
        let sy = rect.height() * margin / h;
        self.scale = sx.min(sy).clamp(0.05, 40.0);
    }
}

/// Bounding box over all station positions (falls back to the default canvas).
fn network_bounds(network: &Network) -> (Vec2, Vec2) {
    let mut it = network.stations.values();
    let Some(first) = it.next() else {
        return (Vec2::ZERO, Vec2::new(1000.0, 500.0));
    };
    let mut min = first.pos;
    let mut max = first.pos;
    for s in it {
        min.x = min.x.min(s.pos.x);
        min.y = min.y.min(s.pos.y);
        max.x = max.x.max(s.pos.x);
        max.y = max.y.max(s.pos.y);
    }
    (min, max)
}
