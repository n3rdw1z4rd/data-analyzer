//! Deciding where nodes go: by links, on a globe, or along axes. Also the time
//! strip, which decides when they show.

use std::time::Instant;

use eframe::egui;
use glam::Vec2;

use da_analysis::filter::Step;

use super::App;
use super::scaling::PIECES;
use crate::dataset::{Along, Arrangement};
use crate::jobs::LayoutJob;
use crate::timeline::Timeline;

/// How long nodes take to move to a new arrangement, in seconds.
const MOVE_TIME: f32 = 0.8;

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
        self.recolor();
    }

    /// Put nodes back where they were before links stopped deciding that. If those
    /// places are gone, let the links decide again.
    pub(super) fn back_to_links(&mut self, ctx: &egui::Context) {
        let places = self.link_places.take();
        let Some(d) = &mut self.dataset else { return };
        match places.filter(|p| p.len() == d.positions.len()) {
            Some(places) => {
                let from = d.positions.clone();
                self.layout = None;
                d.arrangement = Arrangement::Links;
                d.along = [Along::Links; 3];
                d.set_missing(vec![false; places.len()]);
                d.move_to(places);
                self.start_moving(from);
            }
            None => self.arrange_by_links(ctx),
        }
    }

    /// Leave out nodes without links, or show them again.
    pub(super) fn hide_unlinked(&mut self, ctx: &egui::Context, hide: bool) {
        let Some(d) = &mut self.dataset else { return };
        d.set_hide_unlinked(hide);
        let (arrangement, along) = (d.arrangement, d.along);
        match arrangement {
            Arrangement::Links => {
                self.arrange_by_links(ctx);
            }
            Arrangement::Globe => self.arrange_on_globe(),
            Arrangement::Axes => self.arrange_on_axes(ctx, along),
            Arrangement::Scattered => self.scatter(),
            Arrangement::Random => self.arrange_at_random(),
            Arrangement::Folders => self.arrange_in_folders(),
            Arrangement::Orbits => self.arrange_on_orbits(),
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

    /// Scatter the nodes because someone wants that.
    pub(super) fn arrange_at_random(&mut self) {
        let Some(d) = &mut self.dataset else { return };
        let from = d.positions.clone();
        d.place_at_random();
        self.layout = None;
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
        let was_globe = d.arrangement == Arrangement::Globe;
        if !d.place_on_globe() {
            // Until someone chooses columns for it, the nodes stay where they are.
            d.arrangement = Arrangement::Globe;
            self.layout = None;
        } else {
            self.layout = None;
            if !was_globe {
                self.turn = None;
                self.camera.face(d.center);
            }
            self.start_moving(from);
        }
    }

    /// Put planets and the like on their orbits.
    pub(super) fn arrange_on_orbits(&mut self) {
        let Some(d) = &mut self.dataset else { return };
        let from = d.positions.clone();
        if d.place_on_orbits() {
            self.layout = None;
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
        self.tools.make_room(&Step::Layout);
        let Some(d) = &mut self.dataset else { return };
        let was_flat = d.along[2] == Along::Flat;
        let is_flat = along[2] == Along::Flat;
        if d.arrangement != Arrangement::Axes || was_flat != is_flat {
            // Flat pictures are best seen from the front.
            self.turn = None;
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
        self.recolor();
        if self.following {
            self.fit();
        } else {
            // What's in the middle stays there, wherever that goes.
            self.look_at_selection();
        }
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

    /// Use a column as time, or none.
    pub(super) fn set_time(&mut self, column: Option<usize>) {
        let Some(d) = &self.dataset else { return };
        self.timeline = column.and_then(|c| Timeline::new(c, &d.network.columns.get(c)?.values));
        self.tools.make_room(&Step::Timeline);
        self.recolor();
    }

    /// Lines, ticks and titles for the axes, drawn over the picture. `lit` is the one that
    /// scrolling would stretch.
    pub(super) fn draw_axes(&self, painter: &egui::Painter, rect: egui::Rect, lit: Option<usize>) {
        let Some(d) = &self.dataset else { return };
        if d.arrangement != Arrangement::Axes {
            return;
        }
        let size = Vec2::new(rect.width(), rect.height());
        let on_screen = |place: [f32; 3]| {
            let (at, _) = self.camera.to_screen(place.into(), size)?;
            Some(rect.min + egui::vec2(at.x, at.y))
        };
        let gray = egui::Color32::from_gray(200);
        let line = egui::Stroke::new(1.5, egui::Color32::from_gray(150));
        let font = egui::FontId::monospace(11.0);
        let origin = d.origin();
        let mut taken: Vec<egui::Rect> = Vec::new();
        let mut write = |at: egui::Pos2, text: &str, color| {
            let text = painter.layout_no_wrap(text.to_string(), font.clone(), color);
            let area = egui::Align2::CENTER_CENTER.anchor_size(at, text.size());
            if taken.iter().all(|t| !t.intersects(area)) {
                let backing = egui::Color32::from_black_alpha(150);
                painter.rect_filled(area.expand(2.0), 2.0, backing);
                painter.galley(area.min, text, color);
                taken.push(area);
            }
        };
        let lanes = || d.lanes.iter().enumerate();
        let half = |i: usize| d.half_along(i).unwrap_or(0.0);
        let along = |i: usize, value: f32| {
            let mut place = origin;
            place[i] = value;
            place
        };
        // Titles first: they matter most when space is short.
        for (i, lane) in lanes() {
            let Some(lane) = lane else { continue };
            let half = half(i);
            let line = match lit == Some(i) {
                true => egui::Stroke::new(3.0, egui::Color32::WHITE),
                false => line,
            };
            let points = d.axis_line(i, PIECES).into_iter().flatten();
            let points: Vec<_> = points.map(|p| on_screen(p.into())).collect();
            for ends in points.windows(2) {
                if let [Some(a), Some(b)] = ends {
                    painter.line_segment([*a, *b], line);
                }
            }
            // At the end that's away from where they all meet.
            let far = if origin[i] > 0.5 * half { -1.12 } else { 1.12 };
            if let Some(end) = on_screen(along(i, half * far)) {
                write(end, &lane.title, egui::Color32::WHITE);
            }
        }
        for (i, lane) in lanes() {
            let Some(lane) = lane else { continue };
            for (at, text) in &lane.ticks {
                let on_line = along(i, at * half(i));
                // Labels go a little to the side of the line.
                let mut outside = on_line;
                for (k, other) in lanes() {
                    if k != i && other.is_some() {
                        let side = if origin[k] > 0.5 * half(k) {
                            0.06
                        } else {
                            -0.06
                        };
                        outside[k] += side * half(k);
                    }
                }
                if let (Some(a), Some(b)) = (on_screen(on_line), on_screen(outside)) {
                    painter.circle_filled(a, 2.0, gray);
                    let short: String = text.chars().take(16).collect();
                    write(b, &short, gray);
                }
            }
        }
    }
}
