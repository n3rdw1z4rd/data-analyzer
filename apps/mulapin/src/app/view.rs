//! The 3D view: the picture, moving around, pointing at nodes, and names.

use std::time::Instant;

use da_render::{FrameInput, OrbitCamera, Settings};
use eframe::{egui, wgpu};
use glam::Vec2;

use super::App;
use super::menu::Command;
use super::words::count_of;
use crate::dataset::Arrangement;
use crate::detail::matching_opacity;
use crate::pins::Spot;

/// The view counts as moving until it has kept still for this long, in seconds.
const STILL_AFTER: f32 = 0.2;
/// Room for each name in the 3D view, in square points. Sets how many are shown.
const ROOM_FOR_NAME: f32 = 9_000.0;
/// Names tried at most, since many won't fit beside others.
const MAX_TRIED: usize = 600;
/// With fewer search results than this, those behind others are named too.
const FEW_FOUND: usize = 40;
/// A node counts as seen if at least this much of it is.
const LEAST_SEEN: f32 = 0.3;
/// While the view keeps moving, look again which nodes can be seen this often, in
/// seconds.
const LOOK_EVERY: f32 = 1.0;
/// Details shown while pointing at a node, and their longest length. The panel
/// has the rest.
const MAX_DETAILS: usize = 12;
const MAX_DETAIL: usize = 60;

/// Where names are on screen, and whose they are.
type Areas<T> = Vec<(egui::Rect, T)>;

/// Which nodes can be seen, and where their names are.
#[derive(Default)]
pub(super) struct Sight {
    /// Nodes that nothing covers, largest on screen first.
    seen: Vec<u32>,
    /// The same, by node.
    is_seen: Vec<bool>,
    /// What the last look was for. Seeing takes some frames.
    looked_at: Option<(OrbitCamera, [u32; 2], f32)>,
    /// Nodes moved or changed since.
    outdated: bool,
    last: Option<Instant>,
    /// The names on screen and their nodes, to click on.
    names: Areas<u32>,
    /// The same for folders.
    folders: Areas<usize>,
}

impl Sight {
    /// There's another network.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    fn sees(&self, node: u32) -> bool {
        self.is_seen.get(node as usize).copied().unwrap_or(false)
    }
}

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
        self.sight.outdated |= self.stale;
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
            // Under everything else, but only known once the inspector is there.
            let line = painter.add(egui::Shape::Noop);
            // While nodes move, nobody is where the dataset says yet.
            if self.moving.is_none() {
                // Shift and scrolling would stretch this one.
                let pointer = response
                    .hover_pos()
                    .filter(|_| !response.dragged() && ctx.input(|i| i.modifiers.shift));
                let lit = pointer.and_then(|p| self.axis_near(p, rect));
                if self.tools.is_empty {
                    let hint = match self.tools.is_end_off() {
                        true => "Nothing to see: Data or Result is switched off in the node graph",
                        false => {
                            "Nothing to see: lead a wire from Data to Result in the node graph"
                        }
                    };
                    let color = ui.visuals().weak_text_color();
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        hint,
                        font,
                        color,
                    );
                } else {
                    self.draw_axes(&painter, rect, lit);
                }
                self.draw_pins(&painter, rect);
                self.look(&ctx, input);
                (self.sight.folders, self.sight.names) = self.names(&painter, rect);
                self.point(&painter, &response, rect, input);
            }
            self.view_cube(ui, rect);
            if self.is_flying() {
                self.draw_aim(&painter, rect);
                ctx.set_cursor_icon(egui::CursorIcon::None);
            }
            self.draw_area(&painter);
            self.draw_scale(&painter);
            let inspector = self.draw_inspector(ui, rect);
            if self.make_room(rect, inspector) {
                ctx.request_repaint();
            }
            if let Some(inspector) = inspector
                && let Some(shape) = self.inspector_lines(rect, inspector)
            {
                painter.set(line, shape);
            }
        }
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
        // picture appears by itself afterward.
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
        let is_selecting = self.drag_area(r, rect);
        let drag = Vec2::new(r.drag_delta().x, r.drag_delta().y);
        let shift = ctx.input(|i| i.modifiers.shift);
        if drag != Vec2::ZERO && !is_selecting {
            if r.dragged_by(egui::PointerButton::Primary) && !shift {
                self.turn = None;
                self.camera.orbit(drag);
            } else {
                self.pan(drag, rect.height());
            }
        }
        if let Some(pointer) = r.hover_pos().filter(|_| r.hovered()) {
            let (scroll, pinch) = ctx.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            if shift && scroll != egui::Vec2::ZERO {
                // With Shift, scrolling counts as sideways.
                self.scale_by(((scroll.x + scroll.y) * 0.004).exp(), pointer, rect);
                self.zoom(pinch);
            } else {
                self.zoom((scroll.y * 0.004).exp() * pinch);
            }
        }
        // Not while typing a number into the panel.
        if !ctx.egui_wants_keyboard_input() {
            // The modifiers as they were at that moment: a quick tap may be over by now.
            let wants_to_fly =
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F));
            if wants_to_fly && self.can(Command::Fly).is_ok() {
                self.take_off(ctx);
            } else if ctx.input(|i| i.key_pressed(egui::Key::F)) {
                self.fit();
            }
            if !self.menu_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                // One thing at a time.
                match self.window.take() {
                    Some(_) => {}
                    None => self.clear_selection(),
                }
            }
        }
    }

    /// Keep up with which nodes can be seen. Waits until the view stops moving, so that
    /// names don't come and go all the time.
    fn look(&mut self, ctx: &egui::Context, input: FrameInput) {
        if let Some(found) = self.renderer.take_look()
            && let (Some(d), Some((camera, size, node_scale))) =
                (&self.dataset, self.sight.looked_at)
        {
            let size = Vec2::from(size.map(|v| v as f32));
            let eye = camera.eye();
            let is_seen = |&(node, share): &(u32, f32)| {
                let Some((at, scale)) = camera.to_screen(d.place(node), size) else {
                    return false;
                };
                if d.is_behind_globe(node, eye) {
                    return false;
                }
                let radius = d.radii[node as usize] * node_scale * scale;
                let whole = std::f32::consts::PI * radius * radius / (size.x * size.y);
                let is_inside = at.cmpge(Vec2::ZERO).all() && at.cmple(size).all();
                is_inside && share >= whole * LEAST_SEEN
            };
            let s = &mut self.sight;
            s.seen = found.iter().filter(|f| is_seen(f)).map(|f| f.0).collect();
            s.is_seen = vec![false; d.radii.len()];
            s.seen.iter().for_each(|&n| s.is_seen[n as usize] = true);
            ctx.request_repaint();
        }
        let now = (input.camera, input.size, input.settings.node_scale);
        let s = &mut self.sight;
        if self.show_names && (s.outdated || s.looked_at != Some(now)) {
            let is_soon = s
                .last
                .is_some_and(|t| t.elapsed().as_secs_f32() < LOOK_EVERY);
            let (device, queue) = (&self.gpu.device, &self.gpu.queue);
            if (self.moved.is_none() || !is_soon) && self.renderer.start_look(device, queue, &input)
            {
                s.looked_at = Some(now);
                s.outdated = false;
                s.last = Some(Instant::now());
            } else {
                // Come back when it has stopped.
                ctx.request_repaint_after_secs(STILL_AFTER);
            }
        }
        if self.renderer.is_looking() {
            ctx.request_repaint();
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
        let pointer = match self.is_flying() {
            true => Some(rect.center()),
            false => pointer,
        };
        // Names lie over the network, so they come first.
        let named = pointer.and_then(|p| {
            let mut names = self.sight.names.iter();
            names.find(|(area, _)| area.contains(p)).map(|(_, n)| *n)
        });
        let folder = pointer.and_then(|p| {
            let mut folders = self.sight.folders.iter();
            folders.find(|(area, _)| area.contains(p)).map(|(_, f)| *f)
        });
        if self.hovered_folder != folder {
            self.hovered_folder = folder;
            ctx.request_repaint();
        }
        match pointer {
            Some(_) if named.is_some() || folder.is_some() => {
                if self.hovered != named {
                    self.hovered = named;
                    ctx.request_repaint();
                }
                self.picked_at = None;
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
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
        let adds = ctx.input(|i| i.modifiers.command || i.modifiers.shift);
        let click = (r.clicked() && !self.turning).then_some(adds);
        if let Some(is_adding) = self.flight_click().or(click) {
            match self.hovered.map(Spot::Node).or(folder.map(Spot::Folder)) {
                Some(what) if is_adding => self.choose_more_at(what),
                Some(what) => {
                    self.go_to_spot(what);
                    // It's what the flight was for, and now there's something to read.
                    self.land_at(ctx, rect.center());
                }
                // Just missed one, probably.
                None if is_adding => {}
                None => self.clear_selection(),
            }
            ctx.request_repaint();
        }
        if let (Some(folder), Some(files)) =
            (folder, self.dataset.as_ref().and_then(|d| d.files.as_ref()))
        {
            let (path, count) = (&files.folders[folder].path, files.counts[folder]);
            let text = format!("{path}/\n{count} files");
            r.clone().on_hover_text_at_pointer(text);
        }
        if let (Some(n), Some(d)) = (self.hovered, &self.dataset) {
            let size = Vec2::new(rect.width(), rect.height());
            // Drawn here rather than by the renderer, so pointing at nodes
            // doesn't redraw the whole network.
            if let Some((at, scale)) = self.camera.to_screen(d.place(n), size) {
                let radius = d.radii[n as usize] * self.settings.node_scale * scale;
                let center = rect.min + egui::vec2(at.x, at.y);
                let ring = egui::Stroke::new(1.5, egui::Color32::WHITE);
                painter.circle_stroke(center, radius.max(4.0) + 1.5, ring);
            }
            let mut text = d.network.names[n as usize].clone();
            for column in d.about().take(MAX_DETAILS) {
                let value = column.values.show(n);
                if !value.is_empty() {
                    let short: String = value.chars().take(MAX_DETAIL).collect();
                    let more = if short.len() < value.len() { "…" } else { "" };
                    text += &format!("\n{}: {short}{more}", column.name);
                }
            }
            if !d.draw_links.is_empty() {
                text += &format!("\n{}", count_of(d.network.degree(n), "link"));
            }
            r.clone().on_hover_text_at_pointer(text);
        }
    }

    /// Which nodes deserve a name just now: the selection and its neighbors, or
    /// what a search found, or the largest on screen. Pins too. Most important first.
    /// Those in plain sight come before the rest, and mostly only they get one. Also
    /// says for each whether it's a main one, or only there to click on.
    fn nodes_to_name(&self) -> Vec<(u32, bool)> {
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
                // Rust: `false` sorts before `true`. The selection itself stays first.
                nodes[1..].sort_by_key(|&n| !self.sight.sees(n));
                nodes
            }
            None if !self.several.nodes.is_empty() => {
                let mut nodes = self.several.nodes.clone();
                nodes.sort_by_key(|&n| !self.sight.sees(n));
                nodes
            }
            None if self.container.is_some() => {
                // What's in the folder. The rest is there to click on.
                let inside = |n: u32| self.container.as_ref().is_some_and(|c| c.has(n));
                let seen = self.sight.seen.iter().copied();
                seen.filter(|&n| inside(n) && table.finds(n)).collect()
            }
            None if table.is_searching() => {
                let seen = self.sight.seen.iter().copied();
                let mut nodes: Vec<u32> = seen.filter(|&n| table.finds(n)).collect();
                // With so few, it matters more where they are.
                if table.rows().len() <= FEW_FOUND {
                    nodes.extend(table.rows().iter().filter(|&&n| !self.sight.sees(n)));
                }
                nodes
            }
            None => {
                // When comparing, what's different matters more than what's large.
                let compared = d.compared().filter(|_| self.paint.is_by_change());
                let mut nodes = compared.map_or(Vec::new(), |c| {
                    [&c.appeared[..], &c.gone, &c.updated].concat()
                });
                // From far away, planets are as small as asteroids. Their links come first.
                if d.arrangement == Arrangement::Orbits {
                    nodes.extend(
                        d.links_to_draw()
                            .iter()
                            .flat_map(|&[body, around]| [around, body]),
                    );
                }
                nodes.retain(|&n| self.sight.sees(n));
                nodes.extend(&self.sight.seen);
                nodes
            }
        };
        // Pins always, right after the selection.
        let pins = d.pins.list().iter().flat_map(|p| match p.spot {
            Spot::Node(n) => vec![n],
            Spot::Link(ends) => ends.to_vec(),
            // Those are written on their circles.
            Spot::Folder(_) => Vec::new(),
        });
        let first = usize::from(self.selected.is_some());
        nodes.splice(first..first, pins);
        let mut nodes: Vec<(u32, bool)> = nodes.into_iter().map(|n| (n, true)).collect();
        if self.has_selection() {
            let others = self.sight.seen.iter().filter(|&&n| table.finds(n));
            nodes.extend(others.map(|&n| (n, false)));
        }
        let is_now = |n: u32| self.timeline.as_ref().is_none_or(|t| t.shows(n));
        nodes.retain(|&(n, _)| d.is_shown(n) && is_now(n));
        nodes.truncate(MAX_TRIED);
        nodes
    }

    /// Write names on folders and beside nodes, leaving out any that would overlap.
    /// Returns where both are.
    fn names(&self, painter: &egui::Painter, rect: egui::Rect) -> (Areas<usize>, Areas<u32>) {
        let Some(d) = self.dataset.as_ref().filter(|_| self.show_names) else {
            return Default::default();
        };
        let size = Vec2::new(rect.width(), rect.height());
        let font = egui::FontId::monospace(12.0);
        let folders = self.folder_names(painter, rect);
        let mut taken: Vec<egui::Rect> = folders.iter().map(|f| f.0).collect();
        let mut names: Vec<(egui::Rect, u32)> = Vec::new();
        let most = (rect.area() / ROOM_FOR_NAME) as usize + 5;
        for (node, is_main) in self.nodes_to_name() {
            // Pins or changes may be on the list twice.
            if names.len() == most || names.iter().any(|(_, n)| *n == node) {
                continue;
            }
            let Some((at, scale)) = self.camera.to_screen(d.place(node), size) else {
                continue;
            };
            let mut radius = d.radii[node as usize] * self.settings.node_scale * scale;
            if self.is_chosen(node) {
                // Room for the ring around it.
                radius = radius * 1.5 + 5.0;
            }
            let at = rect.min + egui::vec2(at.x + radius.max(3.0) + 3.0, at.y);
            let mut name = d.network.names[node as usize].as_str();
            // The circles around it already tell the folder.
            if d.arrangement == Arrangement::Folders {
                name = short_name(name);
            }
            let color = match is_main {
                true => egui::Color32::WHITE,
                false => egui::Color32::from_gray(135),
            };
            let text = painter.layout_no_wrap(name.into(), font.clone(), color);
            let area = egui::Align2::LEFT_CENTER.anchor_size(at, text.size());
            if !rect.contains_rect(area) || taken.iter().any(|t| t.intersects(area)) {
                continue;
            }
            // A dark backing keeps it readable over bright nodes.
            let backing = match self.hovered == Some(node) {
                true => painter.ctx().global_style().visuals.selection.bg_fill,
                false => egui::Color32::from_black_alpha(150),
            };
            let area = area.expand2(egui::vec2(3.0, 0.0));
            painter.rect_filled(area, 3.0, backing);
            painter.galley(area.min + egui::vec2(3.0, 0.0), text, color);
            taken.push(area);
            names.push((area, node));
        }
        (folders, names)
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
