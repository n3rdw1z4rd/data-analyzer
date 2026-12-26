//! Deciding where nodes go: by links, on a globe, or along axes. Also the time
//! strip, which decides when they show.

use std::time::Instant;

use da_analysis::axes::Part;
use da_core::Values;
use eframe::egui;
use glam::Vec2;

use super::App;
use crate::dataset::{Along, Arrangement, Dataset};
use crate::jobs::LayoutJob;
use crate::timeline::Timeline;

/// How long nodes take to move to a new arrangement, in seconds.
const MOVE_TIME: f32 = 0.8;
/// Height of the overview in the time strip, in points.
const TRACK_HEIGHT: f32 = 34.0;

/// Nodes on their way to a new arrangement.
pub(super) struct Moving {
    from: Vec<[f32; 4]>,
    started: Instant,
}

impl App {
    /// Let the links decide where nodes go, in the background.
    pub(super) fn arrange_by_links(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.dataset else { return };
        self.layout = Some(LayoutJob::start(
            ctx,
            d.network_for_places(),
            [true; 3],
            d.hides_unlinked(),
        ));
        d.arrangement = Arrangement::Links;
        d.along = [Along::Links; 3];
        // Coordinates don't matter now, so neither does a lack of them.
        d.set_missing(vec![false; d.positions.len()]);
        self.recolour();
    }

    /// Leave out nodes without links, or show them again.
    pub(super) fn hide_unlinked(&mut self, ctx: &egui::Context, hide: bool) {
        let Some(d) = &mut self.dataset else { return };
        d.set_hide_unlinked(hide);
        let (arrangement, along) = (d.arrangement, d.along);
        match arrangement {
            Arrangement::Links => {
                self.arrange_by_links(ctx);
                self.fit();
            }
            Arrangement::Globe => self.arrange_on_globe(),
            Arrangement::Axes => self.arrange_on_axes(ctx, along),
            Arrangement::Scattered => self.scatter(),
            Arrangement::Folders => self.arrange_in_folders(),
        }
        self.connect();
    }

    /// Scatter the nodes, when there's nothing to place them by.
    pub(super) fn scatter(&mut self) {
        let Some(d) = &mut self.dataset else { return };
        let from = d.positions.clone();
        d.scatter();
        self.start_moving(from);
    }

    /// Put files with others from the same folder.
    pub(super) fn arrange_in_folders(&mut self) {
        let Some(d) = &mut self.dataset else { return };
        let from = d.positions.clone();
        d.place_in_folders();
        self.layout = None;
        self.start_moving(from);
    }

    /// Put the nodes on a globe by their coordinates.
    pub(super) fn arrange_on_globe(&mut self) {
        let Some(d) = &mut self.dataset else { return };
        let from = d.positions.clone();
        if d.place_on_globe() {
            self.layout = None;
            self.camera.face(d.centre);
            self.start_moving(from);
        }
    }

    /// Put the nodes along axes. Any that say "from links" are worked out in the
    /// background.
    pub(super) fn arrange_on_axes(&mut self, ctx: &egui::Context, along: [Along; 3]) {
        if along == [Along::Links; 3] {
            self.arrange_by_links(ctx);
            return;
        }
        let Some(d) = &mut self.dataset else { return };
        let was_flat = d.along[2] == Along::Flat;
        let is_flat = along[2] == Along::Flat;
        if d.arrangement != Arrangement::Axes || was_flat != is_flat {
            // Flat pictures are best seen from the front.
            (self.camera.yaw, self.camera.pitch) = if is_flat { (0.0, 0.0) } else { (0.5, -0.3) };
        }
        let from = d.positions.clone();
        d.place_on_axes(along, d.places.clone());
        let free = along.map(|a| a == Along::Links);
        self.layout = None;
        if free.contains(&true) {
            self.layout = Some(LayoutJob::start(
                ctx,
                d.network_for_places(),
                free,
                d.hides_unlinked(),
            ));
        }
        self.start_moving(from);
    }

    /// Have the nodes glide from old places to the dataset's present ones.
    fn start_moving(&mut self, from: Vec<[f32; 4]>) {
        self.moving = Some(Moving {
            from,
            started: Instant::now(),
        });
        self.hovered = None;
        self.sight.forget();
        self.picked_at = None;
        self.recolour();
        self.fit();
    }

    /// Move gliding nodes a bit farther. Returns whether they're still going.
    pub(super) fn step_moving(&mut self) -> bool {
        let (Some(moving), Some(d)) = (&self.moving, &self.dataset) else {
            return false;
        };
        let t = (moving.started.elapsed().as_secs_f32() / MOVE_TIME).min(1.0);
        // Starts and stops gently.
        let part = t * t * (3.0 - 2.0 * t);
        let between = |(from, to): (&[f32; 4], &[f32; 4])| {
            std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part)
        };
        let done = t >= 1.0;
        if done {
            self.renderer.move_nodes(&self.gpu.queue, &d.positions);
            self.moving = None;
        } else {
            let places: Vec<[f32; 4]> = moving.from.iter().zip(&d.positions).map(between).collect();
            self.renderer.move_nodes(&self.gpu.queue, &places);
        }
        self.nodes_moved = true;
        self.stale = true;
        !done
    }

    /// Choosing what decides x, y, z and time.
    pub(super) fn axes_section(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let is_on_axes = d.arrangement == Arrangement::Axes;
        let mut along = d.along;
        let mut spread = d.spread;
        for (i, (name, choice)) in ["x", "y", "z"].iter().zip(&mut along).enumerate() {
            ui.horizontal(|ui| {
                axis_choice(ui, d, name, choice, i);
            });
        }
        ui.checkbox(&mut spread, "Pull apart nodes at the same spot");
        let mut changed = along != d.along || (is_on_axes && spread != d.spread);
        if let Some((lat, lon)) = d.coordinates
            && ui.button("Flat map").clicked()
        {
            let column = |column| Along::Column {
                column,
                part: Part::Whole,
                log: false,
            };
            along = [column(lon), column(lat), Along::Flat];
            changed = true;
        }

        let now = self.timeline.as_ref().map(|t| t.column);
        let mut chosen = now;
        // With versions, going through those is what time is.
        if d.several_versions().is_none() {
            ui.label("Time");
            egui::ComboBox::from_id_salt("time")
                .width(190.0)
                .selected_text(now.map_or("not used", |c| &d.network.columns[c].name))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, "not used");
                    for (i, column) in d.network.columns.iter().enumerate() {
                        if !matches!(column.values, Values::Text(_)) {
                            ui.selectable_value(&mut chosen, Some(i), &column.name);
                        }
                    }
                });
        }

        if let Some(d) = &mut self.dataset {
            d.spread = spread;
        }
        if chosen != now {
            self.set_time(chosen);
        }
        if changed {
            self.arrange_on_axes(&ui.ctx().clone(), along);
        }
    }

    /// Use a column as time, or none.
    pub(super) fn set_time(&mut self, column: Option<usize>) {
        let Some(d) = &self.dataset else { return };
        self.timeline = column.and_then(|c| Timeline::new(c, &d.network.columns.get(c)?.values));
        self.recolour();
    }

    /// The button to play or pause.
    pub(super) fn time_play(&mut self, ui: &mut egui::Ui) {
        let Some(t) = &mut self.timeline else { return };
        // As wide either way, so the rest doesn't shift.
        let word = if t.playing { "Pause" } else { "Play " };
        if ui.button(word).clicked() {
            t.toggle();
        }
    }

    /// Everything to go through time with.
    pub(super) fn time_controls(&mut self, ui: &mut egui::Ui) {
        let window = |t: &Timeline| (t.at, t.width, t.building);
        let before = self.timeline.as_ref().map(window);
        ui.horizontal(|ui| {
            self.time_play(ui);
            let (Some(t), Some(d)) = (&mut self.timeline, &self.dataset) else {
                return;
            };
            ui.selectable_value(&mut t.building, true, "Build up");
            ui.selectable_value(&mut t.building, false, "Moving window");
            if !t.building {
                let widths = t.widths();
                let text = t.describe_width();
                let slider = egui::Slider::new(&mut t.width, widths).logarithmic(true);
                ui.add(slider.show_value(false).text(text));
            }
            ui.add(egui::Slider::new(&mut t.duration, 3.0..=120.0).text("seconds to play"));
            ui.label(egui::RichText::new(t.describe()).strong());
            let (count, missing) = (t.count(&d.hidden), t.missing());
            ui.weak(match missing {
                0 => format!("nodes shown: {count}"),
                _ => format!("nodes shown: {count}, without a time: {missing}"),
            });
        });
        if self.timeline.as_ref().map(window) != before {
            self.recolour();
        }
        // The bars take the room that's left.
        let height = (ui.available_height() - 8.0).max(TRACK_HEIGHT);
        self.time_track(ui, height);
    }

    /// How much there is at each time, to click or drag on to go there.
    pub(super) fn time_track(&mut self, ui: &mut egui::Ui, height: f32) {
        let Some(t) = &mut self.timeline else { return };
        let before = t.at;
        let size = egui::vec2(ui.available_width(), height);
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            t.go_to_share((p.x - rect.left()) / rect.width());
            t.playing = false;
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
        let x = |share: f32| rect.left() + rect.width() * share;
        let (start, end) = (t.start_share(), t.share());
        let count = t.bars.len() as f32;
        for (i, &height) in t.bars.iter().enumerate() {
            let (left, right) = (i as f32 / count, (i + 1) as f32 / count);
            let is_now = right > start && left <= end;
            let colour = if is_now {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.inactive.bg_fill
            };
            let top = rect.bottom() - height * (rect.height() - 4.0);
            let bar = egui::Rect::from_min_max(
                egui::pos2(x(left), top),
                egui::pos2(x(right) - 1.0, rect.bottom()),
            );
            painter.rect_filled(bar, 0.0, colour);
        }
        let line = egui::Stroke::new(2.0, egui::Color32::WHITE);
        painter.vline(x(end).min(rect.right() - 1.0), rect.y_range(), line);

        if t.at != before {
            self.recolour();
        }
    }

    /// Lines, ticks and titles for the axes, drawn over the picture.
    pub(super) fn draw_axes(&self, painter: &egui::Painter, rect: egui::Rect) {
        let Some(d) = &self.dataset else { return };
        if d.arrangement != Arrangement::Axes {
            return;
        }
        let size = Vec2::new(rect.width(), rect.height());
        let on_screen = |place: [f32; 3]| {
            let (at, _) = self.camera.to_screen(place.into(), size)?;
            Some(rect.min + egui::vec2(at.x, at.y))
        };
        let grey = egui::Color32::from_gray(150);
        let line = egui::Stroke::new(1.0, egui::Color32::from_gray(90));
        let font = egui::FontId::monospace(11.0);
        let corner = d.corner();
        let mut taken: Vec<egui::Rect> = Vec::new();
        let mut write = |at: egui::Pos2, text: &str, colour| {
            let text = painter.layout_no_wrap(text.to_string(), font.clone(), colour);
            let area = egui::Align2::CENTER_CENTER.anchor_size(at, text.size());
            if taken.iter().all(|t| !t.intersects(area)) {
                let backing = egui::Color32::from_black_alpha(150);
                painter.rect_filled(area.expand(2.0), 2.0, backing);
                painter.galley(area.min, text, colour);
                taken.push(area);
            }
        };
        let lanes = || d.lanes.iter().enumerate();
        let along = |i: usize, value: f32| {
            let mut place = corner;
            place[i] = value;
            place
        };
        // Titles first: they matter most when space is short.
        for (i, lane) in lanes() {
            let Some(lane) = lane else { continue };
            // In pieces, so the part in front of the eye still shows when the rest
            // is behind it.
            let point = |k: i32| on_screen(along(i, lane.half * (k as f32 / 16.0 - 1.0)));
            for k in 0..32 {
                if let (Some(a), Some(b)) = (point(k), point(k + 1)) {
                    painter.line_segment([a, b], line);
                }
            }
            if let Some(end) = on_screen(along(i, lane.half * 1.12)) {
                write(end, &lane.title, egui::Color32::WHITE);
            }
        }
        for (i, lane) in lanes() {
            let Some(lane) = lane else { continue };
            for (at, text) in &lane.ticks {
                let on_line = along(i, at * lane.half);
                // Labels go a little outside, away from the nodes.
                let mut outside = on_line;
                for (k, value) in outside.iter_mut().enumerate() {
                    if k != i {
                        *value *= 1.06;
                    }
                }
                if let (Some(a), Some(b)) = (on_screen(on_line), on_screen(outside)) {
                    painter.circle_filled(a, 2.0, grey);
                    let short: String = text.chars().take(16).collect();
                    write(b, &short, grey);
                }
            }
        }
    }
}

/// A picker for what decides one axis.
fn axis_choice(ui: &mut egui::Ui, d: &Dataset, name: &str, choice: &mut Along, i: usize) {
    let title = |column: usize, part: Part| {
        let name = &d.network.columns[column].name;
        match part {
            Part::Whole => name.clone(),
            _ => format!("{name}: {}", part.word()),
        }
    };
    let shown = match *choice {
        _ if d.arrangement == Arrangement::Globe => "on a globe".into(),
        _ if d.arrangement == Arrangement::Scattered => "at random".into(),
        Along::Flat => "flat".into(),
        Along::Links => "from links".into(),
        Along::Column { column, part, .. } => title(column, part),
    };
    // Going by the column alone, since the scale has its own tick box.
    let is_chosen = |c: usize, p: Part| matches!(*choice, Along::Column { column, part, .. } if (column, part) == (c, p));
    let mut picked = None;
    egui::ComboBox::new(("axis", i), name)
        .width(190.0)
        .truncate()
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(*choice == Along::Flat, "flat")
                .clicked()
            {
                picked = Some(Along::Flat);
            }
            if !d.draw_links.is_empty()
                && ui
                    .selectable_label(*choice == Along::Links, "from links")
                    .clicked()
            {
                picked = Some(Along::Links);
            }
            for (column, c) in d.network.columns.iter().enumerate() {
                let parts = match c.values {
                    Values::Time(_) => &Part::ALL[..],
                    _ => &Part::ALL[..1],
                };
                for &part in parts {
                    let chosen = is_chosen(column, part);
                    if ui.selectable_label(chosen, title(column, part)).clicked() && !chosen {
                        let log = d.suits_log(column);
                        picked = Some(Along::Column { column, part, log });
                    }
                }
            }
        });
    if let Some(picked) = picked {
        *choice = picked;
    }
    if let Along::Column { column, log, .. } = choice
        && matches!(d.network.columns[*column].values, Values::Number(_))
    {
        ui.checkbox(log, "log")
            .on_hover_text("Makes each power of ten equally long. Only shows values above 0.");
    }
}
