//! The Timeline tool: going through time, or from version to version.

use da_core::Values;
use eframe::egui;

use super::analyses::Listed;
use super::details;
use super::looks::{Controls, Wish};
use crate::dataset::Dataset;
use crate::timeline::Timeline;
use crate::versions::Versions;

/// How wide the bars are, and with them the tool.
const WIDTH: f32 = 420.0;
/// How high the bars are.
const HEIGHT: f32 = 48.0;
/// How close to the start of a slice the pointer has to be to drag that.
const EDGE: f32 = 7.0;

/// What decides which nodes show at this moment, to notice when that changes.
pub(super) fn window(timeline: Option<&Timeline>) -> Option<(f64, f64, bool)> {
    timeline.map(|t| (t.at, t.width, t.building))
}

impl Controls<'_> {
    /// Choosing what to play through, and playing it.
    pub fn timeline_tool(&mut self, ui: &mut egui::Ui) {
        let d = self.dataset;
        // Going through versions takes the place of time.
        if let Some(v) = d.several_versions() {
            ui.set_max_width(WIDTH);
            ui.add_enabled_ui(!self.busy, |ui| self.versions(ui, v));
            return;
        }
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.busy, |ui| time_choice(ui, d, &mut self.looks.time));
            if let Some(t) = &mut self.timeline
                && play_button(ui, t.playing)
            {
                t.toggle();
            }
        });
        if let Some(t) = &mut self.timeline {
            ui.set_max_width(WIDTH);
            time(ui, d, t);
            return;
        }
        let is_text = |values: &Values| matches!(values, Values::Text(_));
        if d.network.columns.iter().all(|c| is_text(&c.values)) {
            ui.weak("There are no dates or numbers. A Table tool reads dates in text.");
        }
    }

    /// Going through versions, and choosing which to compare.
    fn versions(&mut self, ui: &mut egui::Ui, v: &Versions) {
        ui.horizontal(|ui| {
            if play_button(ui, v.playing) {
                self.wish = Some(Wish::PlayVersions);
            }
            let hint = "Or press the left and right arrow keys";
            let back = ui.add_enabled(v.now > 0, egui::Button::new("Back"));
            if back.on_hover_text(hint).clicked() {
                self.wish = Some(Wish::GoToVersion(v.now - 1));
            }
            let next = ui.add_enabled(v.now + 1 < v.count(), egui::Button::new("Next"));
            if next.on_hover_text(hint).clicked() {
                self.wish = Some(Wish::GoToVersion(v.now + 1));
            }
            ui.label(egui::RichText::new(v.describe()).strong());
        });
        // Commits can say a lot, so on a line of its own.
        let about = format!("{}: {}", v.describe_change(), v.version().name);
        ui.add(egui::Label::new(about).truncate());
        self.version_track(ui, v);
        let mut duration = v.duration;
        if duration_choice(ui, &mut duration) {
            self.wish = Some(Wish::PlayVersionsIn(duration));
        }

        let was = v.compared.as_ref().map(|c| c.base);
        let mut base = was;
        ui.horizontal(|ui| {
            let mut compares = base.is_some();
            let hint = "Shows what's different. Shift-click the bars to choose which.";
            let check = ui.checkbox(&mut compares, "Compare with");
            if check.on_hover_text(hint).changed() {
                // From the start, or from here on if this is the start.
                base = compares.then(|| if v.now == 0 { v.count() - 1 } else { 0 });
            }
            if let Some(base) = &mut base {
                let mut number = *base + 1;
                ui.add(egui::DragValue::new(&mut number).range(1..=v.count()));
                *base = number - 1;
                if v.now > 0 && ui.button("The one before").clicked() {
                    *base = v.now - 1;
                }
            }
        });
        if let Some(base) = base {
            ui.horizontal(|ui| {
                if ui.button("What's different").clicked() {
                    self.wish = Some(Wish::List(Listed::Differences));
                }
                let name = egui::RichText::new(v.name_of(base)).weak();
                ui.add(egui::Label::new(name).truncate());
            });
        }
        if base != was {
            self.wish = Some(Wish::CompareWith(base));
        }
    }

    /// How much every version changed, to click or drag on to go to one.
    fn version_track(&mut self, ui: &mut egui::Ui, v: &Versions) {
        let size = egui::vec2(WIDTH, HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let mut to = v.now;
        if let Some(p) = response.interact_pointer_pos() {
            let at = v.at_share((p.x - rect.left()) / rect.width());
            if ui.input(|i| i.modifiers.shift) {
                self.wish = Some(Wish::CompareWith(Some(at)));
            } else {
                to = at;
                self.wish = Some(Wish::GoToVersion(at));
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        let width = rect.width() / v.bars.len() as f32;
        let now = v.bar_of(to);
        let base = v.compared.as_ref().map(|c| v.bar_of(c.base));
        for (i, &height) in v.bars.iter().enumerate() {
            let left = rect.left() + i as f32 * width;
            let column = egui::Rect::from_min_max(
                egui::pos2(left, rect.top()),
                egui::pos2(left + (width - 1.0).max(1.0), rect.bottom()),
            );
            let mut color = ui.visuals().widgets.inactive.bg_fill;
            if base == Some(i) {
                painter.rect_filled(column, 0.0, ui.visuals().selection.bg_fill);
            }
            if i == now {
                painter.rect_filled(column, 0.0, egui::Color32::from_gray(70));
                color = egui::Color32::WHITE;
            }
            let mut bar = column;
            *bar.top_mut() = rect.bottom() - height * (rect.height() - 4.0);
            painter.rect_filled(bar, 0.0, color);
        }
    }
}

/// A picker for what's used as time.
fn time_choice(ui: &mut egui::Ui, d: &Dataset, chosen: &mut Option<String>) {
    egui::ComboBox::from_id_salt("time")
        .width(170.0)
        .truncate()
        .selected_text(chosen.clone().unwrap_or("not used".into()))
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, None, "not used");
            let widest = details::widest(&d.network.columns);
            for column in &d.network.columns {
                let is_it = chosen.as_ref() == Some(&column.name);
                if !matches!(column.values, Values::Text(_))
                    && details::line(ui, is_it, &column.name, column.values.example(), widest)
                {
                    *chosen = Some(column.name.clone());
                }
            }
        });
}

/// Returns whether it was clicked.
fn play_button(ui: &mut egui::Ui, is_playing: bool) -> bool {
    // As wide either way, so the rest doesn't shift.
    ui.button(if is_playing { "Pause" } else { "Play " })
        .clicked()
}

/// How long playing everything takes. Returns whether that changed.
fn duration_choice(ui: &mut egui::Ui, seconds: &mut f32) -> bool {
    let slider = egui::Slider::new(seconds, 3.0..=120.0);
    ui.add(slider.text("seconds to play")).changed()
}

/// Everything to go through time with.
fn time(ui: &mut egui::Ui, d: &Dataset, t: &mut Timeline) {
    time_track(ui, t);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(t.describe()).strong());
        let (count, missing) = (t.count(&d.hidden), t.missing());
        ui.weak(match missing {
            0 => format!("nodes shown: {count}"),
            _ => format!("nodes shown: {count}, without a time: {missing}"),
        });
    });
    ui.horizontal(|ui| {
        ui.selectable_value(&mut t.building, true, "everything so far")
            .on_hover_text("Shows all nodes up to the moment, so the picture builds up");
        ui.selectable_value(&mut t.building, false, "only this slice")
            .on_hover_text("Shows only the slice, which moves along as it plays");
        // Always there, or the tool would get wider and move everything around it.
        let text = t.describe_width();
        let widths = t.widths();
        let slider = egui::Slider::new(&mut t.width, widths).logarithmic(true);
        ui.add_enabled(!t.building, slider.show_value(false).text(text));
    });
    duration_choice(ui, &mut t.duration);
}

/// How much there is at each time, to click or drag on to go there.
fn time_track(ui: &mut egui::Ui, t: &mut Timeline) {
    let size = egui::vec2(WIDTH, HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let share_at = |p: egui::Pos2| (p.x - rect.left()) / rect.width();
    // A slice gets longer or shorter by dragging where it begins.
    let edge = |p: egui::Pos2, t: &Timeline| {
        let start = rect.left() + rect.width() * t.start_share();
        let end = rect.left() + rect.width() * t.share();
        !t.building && (p.x - start).abs() < EDGE.min((end - start) / 2.0)
    };
    let is_edge = response.id.with("edge");
    if response.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.any_pressed())
        && let Some(p) = response.interact_pointer_pos()
    {
        let is_it = edge(p, t);
        ui.data_mut(|data| data.insert_temp(is_edge, is_it));
    }
    let is_sizing = ui.data(|data| data.get_temp::<bool>(is_edge)) == Some(true);
    if let Some(p) = response.interact_pointer_pos() {
        match is_sizing {
            true => t.begin_at_share(share_at(p)),
            false => {
                t.go_to_share(share_at(p));
                t.playing = false;
            }
        }
    }
    let is_near = response.hover_pos().is_some_and(|p| edge(p, t));
    let response = match is_near || (is_sizing && response.dragged()) {
        true => response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal),
        false => response,
    };
    response.on_hover_text(match t.building {
        true => "Click or drag to go to a moment",
        false => "Drag to move the slice, or its left edge to make it longer or shorter",
    });
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let x = |share: f32| rect.left() + rect.width() * share;
    let (start, end) = (t.start_share(), t.share());
    let count = t.bars.len() as f32;
    for (i, &height) in t.bars.iter().enumerate() {
        let (left, right) = (i as f32 / count, (i + 1) as f32 / count);
        let is_now = right > start && left <= end;
        let color = match is_now {
            true => ui.visuals().selection.bg_fill,
            false => ui.visuals().widgets.inactive.bg_fill,
        };
        let top = rect.bottom() - height * (rect.height() - 4.0);
        let bar = egui::Rect::from_min_max(
            egui::pos2(x(left), top),
            egui::pos2(x(right) - 1.0, rect.bottom()),
        );
        painter.rect_filled(bar, 0.0, color);
    }
    if !t.building {
        let line = egui::Stroke::new(1.0, egui::Color32::from_gray(190));
        painter.vline(x(start).max(rect.left() + 0.5), rect.y_range(), line);
    }
    let line = egui::Stroke::new(2.0, egui::Color32::WHITE);
    painter.vline(x(end).min(rect.right() - 1.0), rect.y_range(), line);
}
