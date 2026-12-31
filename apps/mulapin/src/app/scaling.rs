//! Stretching everything out in the 3D view, or bringing it closer together.

use std::time::{Duration, Instant};

use eframe::egui;
use glam::{Vec2, Vec3};

use super::App;
use crate::scale::Scale;

/// The scale shows next to the pointer for this long after it changed.
const SHOWN_FOR: Duration = Duration::from_secs(1);
/// Each axis is drawn and measured in this many pieces, so that the part in front of the
/// eye still counts when the rest is behind it.
pub(super) const PIECES: i32 = 32;

impl App {
    /// Stretch everything. What's in the middle of the view stays there.
    pub(super) fn set_scale(&mut self, scale: Scale) {
        let Some(d) = &mut self.dataset else { return };
        let before = d.stretch();
        d.scale = scale;
        let change = d.stretch() / before;
        if change == Vec3::ONE {
            return;
        }
        d.move_to(d.places.clone());
        self.renderer.move_nodes(&self.gpu.queue, &d.positions);
        self.moving = None;
        self.camera.focus *= change;
        if let Some((focus, _)) = &mut self.glide {
            *focus *= change;
        }
        self.following = false;
        self.nodes_moved = true;
        self.stale = true;
        self.picked_at = None;
    }

    /// Scale by scrolling over the 3D view: all of it, or if the axes aren't locked together
    /// the one that's closest to the pointer.
    pub(super) fn scale_by(&mut self, factor: f32, pointer: egui::Pos2, view: egui::Rect) {
        if self.tools.is_off(&da_analysis::filter::Step::Layout) {
            return;
        }
        let axis = self.axis_near(pointer, view).unwrap_or(0);
        let Some(d) = &self.dataset else { return };
        let mut scale = d.scale;
        scale.set(axis, scale.along(axis) * factor);
        self.tools.have_layout();
        self.set_scale(scale);
        self.scaled = Some((Instant::now(), axis));
    }

    /// The axis closest to the pointer, if each has a scale of its own.
    pub(super) fn axis_near(&self, pointer: egui::Pos2, view: egui::Rect) -> Option<usize> {
        let d = self.dataset.as_ref()?;
        if d.scale.locked {
            return None;
        }
        let size = Vec2::new(view.width(), view.height());
        let on_screen = |place: Vec3| {
            let (at, _) = self.camera.to_screen(place, size)?;
            Some(view.min + egui::vec2(at.x, at.y))
        };
        let distance = |axis: usize| {
            let line: Vec<_> = match d.axis_line(axis, PIECES) {
                Some(line) => line.map(on_screen).collect(),
                // No axis is drawn, so it's one through the middle of the view.
                None => {
                    let mut along = Vec3::ZERO;
                    along[axis] = self.camera.distance / PIECES as f32;
                    let middle = self.camera.focus;
                    let line = (-PIECES / 2..=PIECES / 2).map(|k| middle + along * k as f32);
                    line.map(on_screen).collect()
                }
            };
            let pieces = line
                .windows(2)
                .filter_map(|ends| Some([ends[0]?, ends[1]?]));
            let distances = pieces.map(|ends| to_line(pointer, ends));
            Some((distances.reduce(f32::min)?, axis))
        };
        let all = (0..3).filter_map(distance);
        all.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, axis)| axis)
    }

    /// Say what the scale is now, next to the pointer, right after scrolling changed it.
    pub(super) fn draw_scale(&self, painter: &egui::Painter) {
        let (Some((when, axis)), Some(d)) = (self.scaled, &self.dataset) else {
            return;
        };
        let Some(left) = SHOWN_FOR.checked_sub(when.elapsed()) else {
            return;
        };
        painter.ctx().request_repaint_after(left);
        let Some(at) = painter.ctx().input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let name = match d.scale.locked {
            true => "",
            false => ["x ", "y ", "z "][axis],
        };
        let text = format!("{name}×{:.2}", d.scale.along(axis));
        let font = egui::FontId::monospace(13.0);
        let text = painter.layout_no_wrap(text, font, egui::Color32::WHITE);
        let corner = at + egui::vec2(14.0, -8.0 - text.size().y);
        let area = egui::Rect::from_min_size(corner, text.size()).expand(4.0);
        painter.rect_filled(area, 3.0, egui::Color32::BLACK.gamma_multiply(0.75));
        painter.galley(corner, text, egui::Color32::WHITE);
    }
}

/// How far a point is from the line between two others.
fn to_line(point: egui::Pos2, [a, b]: [egui::Pos2; 2]) -> f32 {
    let along = b - a;
    let part = (point - a).dot(along) / along.length_sq().max(f32::MIN_POSITIVE);
    point.distance(a + along * part.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_to_the_nearest_part_of_a_line() {
        let line = [egui::pos2(0.0, 0.0), egui::pos2(10.0, 0.0)];
        assert_eq!(to_line(egui::pos2(4.0, 3.0), line), 3.0);
        assert_eq!(to_line(egui::pos2(13.0, 4.0), line), 5.0);
        assert_eq!(to_line(egui::pos2(3.0, 4.0), [line[0]; 2]), 5.0);
    }
}
