//! The cube in a corner of the 3D view. It turns along with the view, and a click on one
//! of its sides or corners shows the network from there.

use eframe::egui;
use glam::{Vec2, Vec3, Vec3Swizzles};

use super::App;
use super::menu::Command;

/// Half as long as an edge of the cube, in points.
const HALF: f32 = 30.0;
/// How much of an edge each corner cuts off, where half an edge is 1.
const CUT: f32 = 0.45;
/// Room for the cube, however it's turned.
const ROOM: f32 = 104.0;
/// How far it stays away from the edges of the view.
const MARGIN: f32 = 10.0;
/// Names are only on sides that face the eye at least this much, where 1 is fully.
const READABLE: f32 = 0.45;

/// A flat part of the cube to click on.
struct Part {
    /// Where it is, seen from the middle.
    side: Vec3,
    /// Its outline, in order.
    outline: Vec<Vec3>,
    name: String,
    /// Which way it is, such as `+x`. Blank for corners.
    axis: &'static str,
}

/// Six sides, and the eight corners between them.
fn parts() -> Vec<Part> {
    let sides = [
        (Vec3::Z, "Front", "+z"),
        (Vec3::NEG_Z, "Back", "−z"),
        (Vec3::X, "Right", "+x"),
        (Vec3::NEG_X, "Left", "−x"),
        (Vec3::Y, "Top", "+y"),
        (Vec3::NEG_Y, "Bottom", "−y"),
    ];
    let k = 1.0 - CUT;
    // A square without its corners.
    let around = [
        (k, 1.0),
        (1.0, k),
        (1.0, -k),
        (k, -1.0),
        (-k, -1.0),
        (-1.0, -k),
        (-1.0, k),
        (-k, 1.0),
    ];
    let mut parts: Vec<Part> = Vec::new();
    for (side, name, axis) in sides {
        // Any two directions along the side will do.
        let across = side.yzx();
        let along = side.cross(across);
        parts.push(Part {
            side,
            outline: around.map(|(x, y)| side + across * x + along * y).to_vec(),
            name: name.into(),
            axis,
        });
    }
    for (z, front) in [(1.0, "front"), (-1.0, "back")] {
        for (x, right) in [(1.0, "right"), (-1.0, "left")] {
            for (y, top) in [(1.0, "Top"), (-1.0, "Bottom")] {
                let side = Vec3::new(x, y, z);
                let cut = [
                    Vec3::new(k, 1.0, 1.0),
                    Vec3::new(1.0, k, 1.0),
                    Vec3::new(1.0, 1.0, k),
                ];
                parts.push(Part {
                    side,
                    outline: cut.map(|c| c * side).to_vec(),
                    name: format!("{top}, {front} and {right}"),
                    axis: "",
                });
            }
        }
    }
    parts
}

/// Whether a point is inside an outline that has no dents.
fn is_inside(outline: &[egui::Pos2], point: egui::Pos2) -> bool {
    let next = outline.iter().cycle().skip(1);
    let turns = outline.iter().zip(next).map(|(&a, &b)| {
        let (along, to) = (b - a, point - a);
        along.x * to.y - along.y * to.x
    });
    let (mut left, mut right) = (false, false);
    for turn in turns {
        left |= turn < 0.0;
        right |= turn > 0.0;
    }
    !(left && right)
}

impl App {
    /// Draw the cube at the lower left, and turn the view when it's clicked or dragged.
    pub(super) fn view_cube(&mut self, ui: &mut egui::Ui, view: egui::Rect) {
        // In a tiny view it would cover too much.
        if view.width() < 3.0 * ROOM || view.height() < 2.0 * ROOM {
            return;
        }
        let corner = view.left_bottom() + egui::vec2(MARGIN, -MARGIN - ROOM);
        let area = egui::Rect::from_min_size(corner, egui::Vec2::splat(ROOM));
        let id = ui.scope_id().with("view cube");
        let mut response = ui.interact(area, id, egui::Sense::click_and_drag());
        if response.dragged_by(egui::PointerButton::Primary) {
            let drag = response.drag_delta();
            self.turn = None;
            self.camera.orbit(Vec2::new(drag.x, drag.y));
        }

        let painter = ui.painter_at(view);
        let to_eye = self.camera.rotation().inverse();
        let place = |p: &Vec3| {
            let p = to_eye * *p * HALF;
            area.center() + egui::vec2(p.x, -p.y)
        };
        let pointer = response.hover_pos().filter(|_| !response.dragged());
        let mut pointed = None;
        for part in parts() {
            // The camera looks along its own −z, so what faces it has a positive z.
            let facing = (to_eye * part.side.normalize()).z;
            if facing <= 0.0 {
                continue;
            }
            // What faces the eye never overlaps, so any order will do.
            let outline: Vec<egui::Pos2> = part.outline.iter().map(place).collect();
            let is_pointed = pointer.is_some_and(|p| is_inside(&outline, p));
            let visuals = ui.visuals();
            let fill = match is_pointed {
                true => visuals.selection.bg_fill,
                false => egui::Color32::from_gray(38 + (30.0 * facing) as u8),
            };
            let line = egui::Stroke::new(1.0, egui::Color32::from_gray(120));
            // The lines go around separately, or they'd stick out where they meet.
            let next = outline.iter().cycle().skip(1);
            let edges: Vec<_> = outline.iter().zip(next).map(|(&a, &b)| [a, b]).collect();
            painter.add(egui::Shape::convex_polygon(
                outline,
                fill,
                egui::Stroke::NONE,
            ));
            for edge in edges {
                painter.line_segment(edge, line);
            }
            let is_corner = part.outline.len() == 3;
            if !is_corner && facing > READABLE {
                let (middle, color) = (place(&part.side), visuals.strong_text_color());
                let write = |text: &str, down: f32| {
                    let (at, font) = (egui::vec2(0.0, down), egui::FontId::monospace(11.0));
                    painter.text(middle + at, egui::Align2::CENTER_CENTER, text, font, color);
                };
                write(&part.name, -6.0);
                write(part.axis, 7.0);
            }
            if is_pointed {
                pointed = Some(part);
            }
        }
        self.flight_button(ui, area);
        let Some(part) = pointed else { return };
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hint = match part.axis {
            "" => part.name,
            axis => format!("{} ({axis})", part.name),
        };
        if response.on_hover_text(hint).clicked() {
            self.look_from(part.side);
        }
    }

    /// Beside the cube: a button to fly, and while flying what the keys do.
    fn flight_button(&mut self, ui: &mut egui::Ui, cube: egui::Rect) {
        let at = cube.right_bottom() + egui::vec2(4.0, -34.0);
        if self.is_flying() {
            let hint = "WASD move · Q, E down and up · Shift faster\n\
                        Click selects · Esc stops flying";
            let color = ui.visuals().text_color();
            let font = egui::FontId::monospace(11.0);
            let text = ui.painter().layout_no_wrap(hint.into(), font, color);
            // Nodes go by behind it.
            let area = egui::Rect::from_min_size(at, text.size()).expand(4.0);
            let dark = egui::Color32::BLACK.gamma_multiply(0.75);
            ui.painter().rect_filled(area, 3.0, dark);
            ui.painter().galley(at, text, color);
            return;
        }
        let can = self.can(Command::Fly);
        let ctx = ui.ctx().clone();
        let area = egui::Rect::from_min_size(at, egui::vec2(44.0, 24.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
        let button = ui.add_enabled(can.is_ok(), egui::Button::new("Fly"));
        let hint = format!("Fly through the network ({})", Command::Fly.keys(&ctx));
        let button = button.on_disabled_hover_text(can.err().unwrap_or_default());
        if button.on_hover_text(hint).clicked() {
            self.run(&ctx, Command::Fly);
        }
    }

    /// Glide around to see the network from another side.
    fn look_from(&mut self, side: Vec3) {
        let (yaw, pitch) = self.camera.from_side(side);
        self.turning = false;
        self.turn = Some((yaw, pitch));
        if self.following {
            // How far away to be depends on the side.
            let now = (self.camera.yaw, self.camera.pitch);
            (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
            self.fit();
            (self.camera.yaw, self.camera.pitch) = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_close_the_cube() {
        let parts = parts();
        assert_eq!(parts.len(), 14);
        // In a closed solid, two parts share each edge.
        let key = |p: Vec3| (p * 100.0).round().as_ivec3().to_array();
        let mut edges = std::collections::BTreeMap::new();
        for part in &parts {
            let next = part.outline.iter().cycle().skip(1);
            for (&a, &b) in part.outline.iter().zip(next) {
                let mut ends = [key(a), key(b)];
                ends.sort_unstable();
                *edges.entry(ends).or_insert(0) += 1;
            }
            let side = part.side.normalize();
            let depths: Vec<f32> = part.outline.iter().map(|p| p.dot(side)).collect();
            assert!(depths.iter().all(|d| (d - depths[0]).abs() < 1e-5));
        }
        assert!(edges.values().all(|&count| count == 2), "{edges:?}");
    }

    #[test]
    fn tells_inside_from_outside() {
        let at = |x, y| egui::pos2(x, y);
        let mut outline = vec![at(0.0, 0.0), at(10.0, 0.0), at(0.0, 10.0)];
        for _ in 0..2 {
            assert!(is_inside(&outline, at(2.0, 2.0)));
            assert!(!is_inside(&outline, at(8.0, 8.0)));
            // The same the other way around.
            outline.reverse();
        }
    }
}
