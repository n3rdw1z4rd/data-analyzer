//! Editing the colors of numbers and dates: a bar that runs from low to high, with points
//! to click and drag.

use da_analysis::axes;
use da_analysis::gradient::{Gradient, MOST};
use da_core::time;
use eframe::egui;

use crate::color::Ramp;

/// How wide and tall the bar is.
const BAR: egui::Vec2 = egui::vec2(290.0, 16.0);
/// How large its points are.
const POINT: f32 = 6.0;

/// The bar, and what its ends stand for.
pub(super) fn editor(ui: &mut egui::Ui, gradient: &mut Gradient, ramp: &Ramp) {
    // Half of a point sticks out at either end.
    let size = BAR + egui::vec2(2.0 * POINT, 2.0 * POINT + 2.0);
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let bar = egui::Rect::from_min_size(area.min + egui::vec2(POINT, 0.0), BAR);
    let response = ui.interact(bar, ui.scope_id().with("gradient"), egui::Sense::click());
    draw(ui.painter(), bar, &gradient.table());

    let share = |at: egui::Pos2| (at.x - bar.left()) / bar.width();
    let popup = |point: usize| response.id.with(("color of", point));
    let mut removed = None;
    for (i, point) in gradient.points().to_vec().into_iter().enumerate() {
        let x = egui::lerp(bar.x_range(), point.at);
        let center = egui::pos2(x, bar.bottom() + POINT);
        let area = egui::Rect::from_center_size(center, egui::Vec2::splat(2.0 * POINT));
        let handle = ui.interact(area, response.id.with(i), egui::Sense::click_and_drag());
        if let Some(at) = handle.interact_pointer_pos().filter(|_| handle.dragged()) {
            gradient.shift(i, share(at));
        }
        let line = match handle.hovered() || egui::Popup::is_id_open(ui.ctx(), popup(i)) {
            true => egui::Stroke::new(2.0, egui::Color32::WHITE),
            false => egui::Stroke::new(1.0, egui::Color32::from_gray(190)),
        };
        let [r, g, b] = point.color;
        let color = egui::Color32::from_rgb(r, g, b);
        ui.painter().circle(center, POINT - 1.0, color, line);
        let value = show(ramp, gradient.points()[i].at);
        let handle = handle.on_hover_text(format!("{value}\nDrag to move, click to change"));
        egui::Popup::menu(&handle)
            .id(popup(i))
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if let Some(color) = picker(ui, point.color) {
                    gradient.paint(i, color);
                }
                ui.horizontal(|ui| {
                    place(ui, gradient, i, ramp);
                    let button = egui::Button::new("Remove");
                    if ui.add_enabled(gradient.can_remove(), button).clicked() {
                        removed = Some(i);
                        ui.close();
                    }
                });
            });
    }
    if let Some(point) = removed {
        gradient.remove(point);
    }
    let hint = match gradient.points().len() < MOST {
        true => "Click to add a point",
        false => "There's no room for more points",
    };
    if let Some(at) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())
        && let Some(new) = gradient.add(share(at))
    {
        egui::Popup::open_id(ui.ctx(), popup(new));
    }
    response.on_hover_text(hint);

    values(ui, bar, gradient, ramp);
    if ramp.has_missing {
        ui.weak("Nodes without a value are gray.");
    }
    if !gradient.is_usual() && ui.small_button("Reset colors").clicked() {
        *gradient = Gradient::default();
    }
}

/// The value under each point, and what the ends stand for where no point says so.
fn values(ui: &mut egui::Ui, bar: egui::Rect, gradient: &Gradient, ramp: &Ramp) {
    let (strong, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
    let points = gradient.points().iter().map(|p| (p.at, strong));
    let mut labels: Vec<(f32, String, egui::Color32)> = points
        .map(|(at, color)| (at, show(ramp, at), color))
        .collect();
    for end in [0.0, 1.0] {
        let text = show(ramp, end);
        if labels.iter().all(|(_, other, _)| *other != text) {
            labels.push((end, text, weak));
        }
    }
    let font = egui::TextStyle::Body.resolve(ui.style());
    let room = bar.x_range().expand(POINT);
    let texts: Vec<_> = labels
        .into_iter()
        .map(|(at, text, color)| {
            let text = ui.painter().layout_no_wrap(text, font.clone(), color);
            // Below the middle of its point, but never past the ends of the bar.
            let most = (room.max - text.size().x).max(room.min);
            let left = egui::lerp(bar.x_range(), at) - text.size().x / 2.0;
            (left.clamp(room.min, most), text)
        })
        .collect();
    let spans = texts
        .iter()
        .map(|(left, text)| (*left, left + text.size().x));
    let lines = lines_for(&spans.collect::<Vec<_>>());
    let height = ui.text_style_height(&egui::TextStyle::Body);
    let count = lines.iter().max().map_or(0, |last| last + 1);
    let size = egui::vec2(room.span(), height * count as f32);
    let (area, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    for ((left, text), line) in texts.into_iter().zip(lines) {
        let at = egui::pos2(left, area.top() + height * line as f32);
        ui.painter().galley(at, text, strong);
    }
}

/// Which line each text goes on, from where it starts and ends: the first one where it
/// doesn't touch those before it.
fn lines_for(spans: &[(f32, f32)]) -> Vec<usize> {
    const GAP: f32 = 6.0;
    let mut lines: Vec<Vec<(f32, f32)>> = Vec::new();
    let place = |&(start, end): &(f32, f32)| {
        let is_free = |line: &Vec<(f32, f32)>| {
            let mut others = line.iter();
            others.all(|&(a, b)| end + GAP <= a || b + GAP <= start)
        };
        let line = lines.iter().position(is_free).unwrap_or(lines.len());
        if line == lines.len() {
            lines.push(Vec::new());
        }
        lines[line].push((start, end));
        line
    };
    spans.iter().map(place).collect()
}

/// Choosing a color. Returns it if it changed.
pub(super) fn picker(ui: &mut egui::Ui, [r, g, b]: [u8; 3]) -> Option<[u8; 3]> {
    let mut color = egui::Color32::from_rgb(r, g, b);
    let alpha = egui::color_picker::Alpha::Opaque;
    let is_new = egui::color_picker::color_picker_color32(ui, &mut color, alpha);
    is_new.then(|| [color.r(), color.g(), color.b()])
}

/// Which value a point is at. Numbers can be typed.
fn place(ui: &mut egui::Ui, gradient: &mut Gradient, point: usize, ramp: &Ramp) {
    let at = gradient.points()[point].at;
    let span = ramp.high - ramp.low;
    if ramp.is_time || span <= 0.0 {
        ui.label(show(ramp, at));
        return;
    }
    let mut value = ramp.low + span * f64::from(at);
    let drag = egui::DragValue::new(&mut value)
        .range(ramp.low..=ramp.high)
        .speed(span / 300.0);
    if ui
        .add(drag)
        .on_hover_text("The value with this color")
        .changed()
    {
        gradient.shift(point, ((value - ramp.low) / span) as f32);
    }
}

/// The value at a place from 0 to 1.
fn show(ramp: &Ramp, at: f32) -> String {
    let span = ramp.high - ramp.low;
    let value = ramp.low + span * f64::from(at);
    match ramp.is_time {
        true => {
            let text = time::format(value as i64);
            // Over many months, the time of day says nothing.
            let day = text.split(' ').next().filter(|_| span > 100.0 * 86_400.0);
            day.map_or(text.clone(), str::to_string)
        }
        false => axes::show(value, span / 100.0),
    }
}

/// The colors next to each other, each running into the next.
fn draw(painter: &egui::Painter, bar: egui::Rect, colors: &[[u8; 3]]) {
    let mut mesh = egui::Mesh::default();
    let last = colors.len().saturating_sub(1).max(1) as f32;
    for (i, &[r, g, b]) in (0u32..).zip(colors) {
        let x = egui::lerp(bar.x_range(), i as f32 / last);
        let color = egui::Color32::from_rgb(r, g, b);
        mesh.colored_vertex(egui::pos2(x, bar.top()), color);
        mesh.colored_vertex(egui::pos2(x, bar.bottom()), color);
        if i > 0 {
            let k = 2 * i;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_that_would_touch_go_on_lines_of_their_own() {
        // Three short ones side by side.
        let short = [(0.0, 30.0), (130.0, 160.0), (260.0, 290.0)];
        assert_eq!(lines_for(&short), [0, 0, 0]);
        // Dates are long: the one in the middle goes below.
        let long = [(0.0, 133.0), (80.0, 213.0), (157.0, 290.0)];
        assert_eq!(lines_for(&long), [0, 1, 0]);
        // All at one place.
        assert_eq!(lines_for(&[(0.0, 30.0); 3]), [0, 1, 2]);
        assert!(lines_for(&[]).is_empty());
    }
}
