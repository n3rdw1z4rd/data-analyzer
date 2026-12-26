//! The 3D view: the picture, moving around, pointing at nodes, and names.

use std::time::Instant;

use da_render::{FrameInput, Settings};
use eframe::{egui, wgpu};
use glam::Vec2;

use super::App;
use crate::dataset::Arrangement;
use crate::detail::matching_opacity;
use crate::pins::Spot;

/// The view counts as moving until it has kept still for this long, in seconds.
const STILL_AFTER: f32 = 0.2;
/// Most names shown at once.
const MAX_NAMES: usize = 40;
/// Details shown while pointing at a node, and their longest length. The panel
/// has the rest.
const MAX_DETAILS: usize = 12;
const MAX_DETAIL: usize = 60;
/// Longer names are cut off in the legend.
const MAX_LEGEND: usize = 24;

impl App {
    /// The 3D view: camera, picture, pointer and legend.
    pub(super) fn view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
        // Leave a strip along the sides to the panels, so that their edges can be
        // caught from here too.
        let edge = ui.style().interaction.resize_grab_radius_side;
        let inner = rect.shrink(edge);
        let response = ui.interact(
            inner,
            ui.scope_id().with("3D view"),
            egui::Sense::click_and_drag(),
        );
        let ratio = ctx.pixels_per_point();
        let size = [rect.width(), rect.height()].map(|v| (v * ratio).round() as u32);
        if size.contains(&0) {
            return;
        }
        self.aspect = rect.aspect_ratio();
        if self.bench.is_none() {
            self.move_camera(&ctx, &response, rect);
        }

        let total = self.dataset.as_ref().map_or(0, |d| d.links_to_draw().len());
        let shown = (total as f64 * self.links_percent as f64 / 100.0).round() as u32;
        let wanted = FrameInput {
            camera: self.camera,
            size,
            pixel_ratio: ratio,
            settings: Settings {
                links_shown: shown,
                ..self.settings
            },
            selected: self.selected,
        };
        let input = self.with_detail(&ctx, wanted);
        if self.stale || self.bench.is_some() || self.picture.is_none_or(|(_, i)| i != input) {
            self.draw(input);
        }
        if let Some((id, _)) = self.picture {
            let all = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter_at(rect)
                .image(id, rect, all, egui::Color32::WHITE);
        }
        if self.bench.is_none() {
            let painter = ui.painter_at(rect);
            // While nodes move, nobody is where the dataset says yet.
            if self.moving.is_none() {
                self.draw_axes(&painter, rect);
                self.draw_pins(&painter, rect);
                self.names(&painter, rect);
                self.point(&painter, &response, rect, input);
            }
        }
        if self.bench.is_none() && self.show_legend {
            self.legend(ui, rect);
        }
        if self.dataset.is_none() && !self.busy() {
            self.welcome(ui, rect);
        }
    }

    /// What to do first, while nothing is open.
    fn welcome(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let area = egui::Rect::from_center_size(rect.center(), egui::vec2(320.0, 110.0));
        let ctx = ui.ctx().clone();
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.vertical_centered(|ui| {
                let what = match self.about.code {
                    Some(_) => "Open a folder with code to begin,\nor drop one here.",
                    None => "Open a file to begin,\nor drop one here.",
                };
                ui.label(what);
                ui.add_space(8.0);
                if self.about.code.is_some() {
                    if ui.button("Open Folder…").clicked() {
                        self.choose_folder(&ctx);
                    }
                } else if ui.button("Open…").clicked() {
                    self.choose_file(&ctx);
                }
            });
        });
    }

    /// While the view moves, lower the number of links to what stays smooth.
    fn with_detail(&mut self, ctx: &egui::Context, wanted: FrameInput) -> FrameInput {
        let moved = self
            .wanted
            .is_some_and(|before| before.camera != wanted.camera)
            || std::mem::take(&mut self.nodes_moved);
        self.wanted = Some(wanted);
        let was_moving = self.moved.is_some();
        if moved {
            self.moved = Some(Instant::now());
        } else if self
            .moved
            .is_some_and(|t| t.elapsed().as_secs_f32() > STILL_AFTER)
        {
            self.moved = None;
        }
        let moving = self.moved.is_some();
        if moving != was_moving {
            self.detail.pause();
        }
        if !moving || !self.fewer_when_moving {
            return wanted;
        }
        // Keep frames coming, so their times mean something and the full
        // picture appears by itself afterwards.
        ctx.request_repaint();

        // Links cost more the more pixels they cover.
        let (distance, size) = self.searched_at;
        let zoomed = wanted.camera.distance / distance;
        if !(0.7..1.4).contains(&zoomed) || size != wanted.size {
            self.searched_at = (wanted.camera.distance, wanted.size);
            self.detail.forget_limit();
        }
        let total = wanted.settings.links_shown;
        if let Some(&frame_ms) = self.frames_ms.back() {
            self.detail.record(frame_ms, total);
        }
        let shown = self.detail.links(total);
        let link_opacity = matching_opacity(wanted.settings.link_opacity, shown, total);
        FrameInput {
            settings: Settings {
                links_sampled: shown,
                link_opacity,
                ..wanted.settings
            },
            ..wanted
        }
    }

    /// Have the renderer make a new picture, and tell egui about it.
    fn draw(&mut self, input: FrameInput) {
        let (device, queue) = (&self.gpu.device, &self.gpu.queue);
        let (view, remade) = self.renderer.draw(device, queue, &input);
        let old = self.picture.map(|(id, _)| id);
        let filter = wgpu::FilterMode::Nearest;
        let id = match old {
            Some(id) if !remade => id,
            Some(id) => {
                let mut egui = self.gpu.renderer.write();
                egui.update_egui_texture_from_wgpu_texture(device, view, filter, id);
                id
            }
            None => self
                .gpu
                .renderer
                .write()
                .register_native_texture(device, view, filter),
        };
        self.picture = Some((id, input));
        self.stale = false;
    }

    /// Apply drags, scrolling and keys.
    fn move_camera(&mut self, ctx: &egui::Context, r: &egui::Response, rect: egui::Rect) {
        let drag = Vec2::new(r.drag_delta().x, r.drag_delta().y);
        let shift = ctx.input(|i| i.modifiers.shift);
        if drag != Vec2::ZERO {
            if r.dragged_by(egui::PointerButton::Primary) && !shift {
                self.camera.orbit(drag);
            } else {
                self.pan(drag, rect.height());
            }
        }
        if r.hovered() {
            let (scroll, pinch) = ctx.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            self.zoom((scroll * 0.004).exp() * pinch);
        }
        // Not while typing a number into the panel.
        if !ctx.egui_wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::F)) {
                self.fit();
            }
            if !self.menu_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.clear_selection();
            }
        }
    }

    /// Find what's under the pointer, and select it on a click.
    fn point(
        &mut self,
        painter: &egui::Painter,
        r: &egui::Response,
        rect: egui::Rect,
        input: FrameInput,
    ) {
        let ctx = painter.ctx();
        if let Some(found) = self.renderer.take_pick() {
            self.hovered = found;
            ctx.request_repaint();
        }
        let pointer = r.hover_pos().filter(|_| !r.dragged() && !self.turning);
        match pointer {
            Some(p) => {
                let at = [p.x - rect.left(), p.y - rect.top()].map(|v| v * input.pixel_ratio);
                // The selection doesn't change what's under the pointer.
                let now = (
                    at,
                    FrameInput {
                        selected: None,
                        ..input
                    },
                );
                if self.picked_at != Some(now)
                    && self
                        .renderer
                        .start_pick(&self.gpu.device, &self.gpu.queue, &input, at)
                {
                    self.picked_at = Some(now);
                }
            }
            None if self.hovered.is_some() => {
                self.hovered = None;
                self.picked_at = None;
                ctx.request_repaint();
            }
            None => self.picked_at = None,
        }
        if self.renderer.is_picking() {
            ctx.request_repaint();
        }
        if r.clicked() && !self.turning {
            match self.hovered {
                Some(node) => {
                    self.go_to(node);
                    if let Some(table) = &mut self.table {
                        table.scroll_to(node);
                    }
                }
                None => self.clear_selection(),
            }
            ctx.request_repaint();
        }
        if let (Some(n), Some(d)) = (self.hovered, &self.dataset) {
            let size = Vec2::new(rect.width(), rect.height());
            // Drawn here rather than by the renderer, so pointing at nodes
            // doesn't redraw the whole network.
            if let Some((at, scale)) = self.camera.to_screen(d.place(n), size) {
                let radius = d.radii[n as usize] * self.settings.node_scale * scale;
                let centre = rect.min + egui::vec2(at.x, at.y);
                let ring = egui::Stroke::new(1.5, egui::Color32::WHITE);
                painter.circle_stroke(centre, radius.max(4.0) + 1.5, ring);
            }
            let mut text = d.network.names[n as usize].clone();
            for column in d.network.columns.iter().take(MAX_DETAILS) {
                let value = column.values.show(n);
                if !value.is_empty() {
                    let short: String = value.chars().take(MAX_DETAIL).collect();
                    let more = if short.len() < value.len() { "…" } else { "" };
                    text += &format!("\n{}: {short}{more}", column.name);
                }
            }
            if !d.draw_links.is_empty() {
                text += &format!("\n{} links", d.network.degree(n));
            }
            r.clone().on_hover_text_at_pointer(text);
        }
    }

    /// Which nodes deserve a name just now: the selection and its neighbours, or
    /// what a search found, or the largest nodes. Pins too. Most important first.
    fn nodes_to_name(&self) -> Vec<u32> {
        let (Some(d), Some(table)) = (&self.dataset, &self.table) else {
            return Vec::new();
        };
        let mut nodes = match self.selected {
            Some(node) => {
                let g = &d.network.graph;
                let end = |id: &u32, end: usize| g.links()[*id as usize][end];
                let mut nodes = vec![node];
                nodes.extend(g.outgoing(node).iter().map(|id| end(id, 1)));
                nodes.extend(g.incoming(node).iter().map(|id| end(id, 0)));
                nodes.extend(self.matching.alike.iter().map(|a| a.node));
                nodes
            }
            None if table.is_searching() => table.rows().to_vec(),
            None => {
                // When comparing, what's different matters more than what's large.
                let compared = d.compared().filter(|_| self.colouring.by_change);
                let mut nodes = compared.map_or(Vec::new(), |c| {
                    [&c.appeared[..], &c.gone, &c.updated].concat()
                });
                nodes.extend(&d.landmarks);
                nodes
            }
        };
        // Pins always, right after the selection.
        let pins = d.pins.list().iter().flat_map(|p| match p.spot {
            Spot::Node(n) => vec![n],
            Spot::Link(ends) => ends.to_vec(),
        });
        let first = usize::from(self.selected.is_some());
        nodes.splice(first..first, pins);
        let is_now = |n: u32| self.timeline.as_ref().is_none_or(|t| t.shows(n));
        nodes.retain(|&n| d.is_shown(n) && is_now(n));
        nodes.truncate(MAX_NAMES);
        nodes
    }

    /// Write names beside nodes, leaving out any that would overlap.
    fn names(&self, painter: &egui::Painter, rect: egui::Rect) {
        let Some(d) = self.dataset.as_ref().filter(|_| self.show_names) else {
            return;
        };
        let size = Vec2::new(rect.width(), rect.height());
        let font = egui::FontId::monospace(12.0);
        let own = self.product.as_ref();
        let mut taken = own.map_or(Vec::new(), |own| own.draw(self, painter, rect));
        for node in self.nodes_to_name() {
            let Some((at, scale)) = self.camera.to_screen(d.place(node), size) else {
                continue;
            };
            let mut radius = d.radii[node as usize] * self.settings.node_scale * scale;
            if self.selected == Some(node) {
                // Room for the ring around it.
                radius = radius * 1.5 + 5.0;
            }
            let at = rect.min + egui::vec2(at.x + radius.max(3.0) + 3.0, at.y);
            let mut name = d.network.names[node as usize].as_str();
            // The circles around it already tell the folder.
            if d.arrangement == Arrangement::Folders {
                name = short_name(name);
            }
            let text = painter.layout_no_wrap(name.into(), font.clone(), egui::Color32::WHITE);
            let area = egui::Align2::LEFT_CENTER.anchor_size(at, text.size());
            if !rect.contains_rect(area) || taken.iter().any(|t| t.intersects(area)) {
                continue;
            }
            // A dark backing keeps it readable over bright nodes.
            let backing = egui::Color32::from_black_alpha(150);
            painter.rect_filled(area.expand2(egui::vec2(3.0, 0.0)), 3.0, backing);
            painter.galley(area.min, text, egui::Color32::WHITE);
            taken.push(area);
        }
    }

    /// What the colours mean.
    fn legend(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(d) = &self.dataset else { return };
        let colouring = &self.colouring;
        if colouring.column.is_none() && !colouring.by_change {
            return;
        }
        // Floats in the corner, with a backing so it's readable over the network.
        egui::Area::new(egui::Id::unique("legend"))
            .fixed_pos(rect.left_bottom() + egui::vec2(12.0, -12.0))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    // Stay inside the 3D view.
                    ui.set_max_width(rect.width() - 40.0);
                    let column = colouring.column.map(|c| d.network.columns[c].name.as_str());
                    let title = column.or(colouring.by_change.then_some("compared"));
                    if let Some(title) = title {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(title);
                            for (i, group) in colouring.groups.iter().enumerate() {
                                let mut short: String = group.chars().take(MAX_LEGEND).collect();
                                if short.len() < group.len() {
                                    short.push('…');
                                }
                                ui.label(entry(ui, colouring.of_group(i), &short));
                            }
                            if colouring.others {
                                let grey = colouring.of_group(colouring.groups.len());
                                let rest = if colouring.by_change {
                                    "the same"
                                } else {
                                    "others"
                                };
                                ui.label(entry(ui, grey, rest));
                            }
                        });
                    }
                });
            });
    }
}

/// A file's name without its folder, unless it's one that many folders have.
fn short_name(path: &str) -> &str {
    let mut slashes = path.rmatch_indices('/').map(|(at, _)| at + 1);
    let Some(own) = slashes.next() else {
        return path;
    };
    let stem = path[own..].split('.').next().unwrap_or("");
    if ["__init__", "index", "lib", "main", "mod"].contains(&stem) {
        return &path[slashes.next().unwrap_or(0)..];
    }
    &path[own..]
}

/// A coloured dot and a name, as one piece of text so that a line can't break
/// between them.
fn entry(ui: &egui::Ui, [r, g, b]: [u8; 3], name: &str) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let format = |color| egui::TextFormat::simple(font.clone(), color);
    let mut text = egui::text::LayoutJob::default();
    text.append("●", 0.0, format(egui::Color32::from_rgb(r, g, b)));
    // This kind of space doesn't allow a break either.
    let name = format!("\u{a0}{}", name.replace(' ', "\u{a0}"));
    text.append(&name, 0.0, format(ui.visuals().text_color()));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_short_but_tell_files_apart() {
        let short = ["a/b/walk.rs", "a/b/mod.rs", "b/__init__.py", "main.c", "x"].map(short_name);
        assert_eq!(
            short,
            ["walk.rs", "b/mod.rs", "b/__init__.py", "main.c", "x"]
        );
    }
}
