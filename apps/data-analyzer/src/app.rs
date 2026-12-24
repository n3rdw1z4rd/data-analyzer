//! The window: a panel of controls beside the 3D view.

use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use da_core::generate::Planted;
use da_render::{FrameInput, NetworkRenderer, OrbitCamera, Settings};
use eframe::{egui, egui_wgpu, wgpu};
use glam::{Vec2, Vec3};

use crate::bench::Bench;
use crate::dataset::{COLORS, Dataset, color_of};
use crate::detail::{Detail, matching_opacity};

/// Radians per second when the camera orbits by itself.
const TURN_SPEED: f32 = 0.35;
/// The view counts as moving until it has kept still for this long, in seconds.
const STILL_AFTER: f32 = 0.2;
/// Linked nodes listed for a selection; the rest are counted.
const MAX_LISTED: usize = 200;

/// Everything the window remembers between frames.
pub struct App {
    gpu: egui_wgpu::RenderState,
    renderer: NetworkRenderer,
    machine: String,

    planted: Planted,
    loading: Option<Receiver<Result<Dataset, String>>>,
    error: Option<String>,
    dataset: Option<Dataset>,

    camera: OrbitCamera,
    settings: Settings,
    links_percent: f32,
    /// Draw fewer links while the view moves, to keep it smooth.
    fewer_when_moving: bool,
    detail: Detail,
    /// When the view last changed.
    moved: Option<Instant>,
    /// What was asked for last frame, to notice changes. Links drawn may differ.
    wanted: Option<FrameInput>,
    /// The eye distance and view size `detail` last searched at.
    searched_at: (f32, [u32; 2]),
    turning: bool,
    vsync: bool,
    selected: Option<u32>,
    hovered: Option<u32>,

    /// The picture egui shows, and what it was drawn from.
    picture: Option<(egui::TextureId, FrameInput)>,
    /// The network or chosen links changed, so the picture is out of date.
    stale: bool,
    /// Where the pointer was at the last pick, to skip repeats.
    picked_at: Option<([f32; 2], FrameInput)>,

    frames_ms: VecDeque<f32>,
    last_frame: Instant,
    gpu_ms: Option<f32>,
    bench: Option<Bench>,
    quit_after_bench: bool,
    report: Option<String>,
}

impl App {
    /// Open with a generated network, and measure drawing speed if asked.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        planted: Planted,
        bench: bool,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let gpu = cc
            .wgpu_render_state
            .clone()
            .ok_or("the window has no GPU device")?;
        let renderer = NetworkRenderer::new(&gpu.device, &gpu.queue)?;
        let info = gpu.adapter.get_info();
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.set_fonts(monospaced());
        Ok(Self {
            machine: format!(
                "{} ({:?}), {}",
                info.name,
                info.backend,
                std::env::consts::OS
            ),
            loading: Some(Dataset::start(planted.clone(), cc.egui_ctx.clone())),
            gpu,
            renderer,
            planted,
            error: None,
            dataset: None,
            camera: OrbitCamera::default(),
            settings: Settings::default(),
            links_percent: 100.0,
            fewer_when_moving: true,
            detail: Detail::new(),
            moved: None,
            wanted: None,
            searched_at: (0.0, [0, 0]),
            turning: false,
            vsync: true,
            selected: None,
            hovered: None,
            picture: None,
            stale: true,
            picked_at: None,
            frames_ms: VecDeque::new(),
            last_frame: Instant::now(),
            gpu_ms: None,
            bench: bench.then(Bench::new),
            quit_after_bench: bench,
            report: None,
        })
    }

    /// Whether to hold off starting anything new.
    fn busy(&self) -> bool {
        self.loading.is_some() || self.bench.is_some()
    }

    /// Show the network once the background thread has made it.
    fn receive_dataset(&mut self) {
        let Some(receiver) = &self.loading else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            // The thread panicked; its message is on the terminal.
            Err(_) => Err("making the network failed".into()),
        };
        self.loading = None;
        let shown = result.and_then(|d| {
            self.renderer.set_network(
                &self.gpu.device,
                &d.network.positions,
                &d.styles,
                &d.draw_links,
            )?;
            Ok(d)
        });
        match shown {
            Ok(dataset) => {
                self.dataset = Some(dataset);
                self.error = None;
                self.selected = None;
                self.hovered = None;
                self.picked_at = None;
                self.stale = true;
                self.fit(1.5);
            }
            Err(e) => self.error = Some(e),
        }
        if self.bench.is_some() && self.dataset.is_none() {
            eprintln!(
                "can't measure: {}",
                self.error.as_deref().unwrap_or("no network")
            );
            std::process::exit(1);
        }
    }

    /// Move the camera so the whole network is in view.
    fn fit(&mut self, aspect: f32) {
        if let Some(d) = &self.dataset {
            self.camera.frame(d.centre, d.radius, aspect);
        }
    }

    /// Select a node and highlight its links, or clear the selection.
    fn select(&mut self, node: Option<u32>) {
        if self.selected == node {
            return;
        }
        self.selected = node;
        let mut chosen = Vec::new();
        if let (Some(n), Some(d)) = (node, &self.dataset) {
            let g = &d.network.graph;
            let ids = g.outgoing(n).iter().chain(g.incoming(n));
            chosen.extend(ids.map(|&id| g.links()[id as usize]));
        }
        self.renderer.set_chosen_links(&self.gpu.device, &chosen);
        self.stale = true;
    }

    /// One step of a running measurement.
    fn step_bench(&mut self, ctx: &egui::Context, gpu_ms: Option<f32>) {
        let (Some(bench), Some(dataset)) = (&mut self.bench, &self.dataset) else {
            return;
        };
        // Drawing nothing to a hidden or empty view would measure nothing.
        let Some((_, drawn)) = &self.picture else {
            return;
        };
        let focused = ctx.input(|i| i.focused);
        let aspect = drawn.size[0] as f32 / drawn.size[1] as f32;
        if let Some(stage) = bench.next(gpu_ms, focused, drawn.settings.links_drawn()) {
            self.links_percent = stage.links_percent;
            self.settings.smooth = stage.smooth;
            self.fewer_when_moving = stage.automatic;
            self.turning = true;
            self.camera.frame(dataset.centre, dataset.radius, aspect);
            self.camera.distance *= stage.distance;
            return;
        }
        let network = format!(
            "{} nodes, {} links",
            dataset.network.graph.node_count(),
            dataset.draw_links.len()
        );
        let report = bench.report(&self.machine, &network, drawn.size);
        println!("{report}");
        self.report = Some(report);
        self.bench = None;
        self.links_percent = 100.0;
        self.settings.smooth = true;
        self.fewer_when_moving = true;
        self.turning = false;
        self.fit(aspect);
        if self.quit_after_bench {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// The controls on the left.
    fn panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.heading("Generated network");
        ui.weak("Sample data with planted communities.");
        ui.add_enabled_ui(!self.busy(), |ui| {
            let p = &mut self.planted;
            egui::Grid::new("network").num_columns(2).show(ui, |ui| {
                ui.label("Nodes");
                ui.add(
                    egui::DragValue::new(&mut p.nodes)
                        .range(1..=1_000_000)
                        .speed(500),
                );
                ui.end_row();
                ui.label("Links");
                ui.add(
                    egui::DragValue::new(&mut p.links)
                        .range(0..=5_000_000)
                        .speed(2_000),
                );
                ui.end_row();
                ui.label("Communities");
                ui.add(egui::DragValue::new(&mut p.communities).range(1..=1_000));
                ui.end_row();
                ui.label("Seed");
                ui.add(egui::DragValue::new(&mut p.seed));
                ui.end_row();
            });
            if ui.button("Generate").clicked() {
                self.loading = Some(Dataset::start(self.planted.clone(), ui.ctx().clone()));
            }
        });
        if self.loading.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Generating");
            });
        }
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }

        ui.separator();
        ui.heading("View");
        ui.add_enabled_ui(self.bench.is_none(), |ui| {
            let s = &mut self.settings;
            ui.add(egui::Slider::new(&mut self.links_percent, 0.0..=100.0).text("% of links"))
                .on_hover_text("The strongest links are kept");
            ui.add(
                egui::Slider::new(&mut s.link_opacity, 0.005..=1.0)
                    .logarithmic(true)
                    .text("link opacity"),
            );
            ui.add(egui::Slider::new(&mut s.link_width, 0.5..=4.0).text("link width"));
            ui.add(egui::Slider::new(&mut s.node_scale, 0.2..=5.0).text("node size"));
            ui.checkbox(&mut s.smooth, "Smooth edges");
            ui.checkbox(&mut self.fewer_when_moving, "Fewer links while moving")
                .on_hover_text("Keeps movement smooth. All links come back when it stops.");
            ui.checkbox(&mut self.turning, "Orbit by itself");
            ui.checkbox(&mut self.vsync, "Match the display's refresh rate");
        });

        ui.separator();
        ui.heading("Selection");
        self.selection(ui);

        ui.separator();
        ui.heading("Speed");
        let n = self.frames_ms.len().max(1) as f32;
        let avg = self.frames_ms.iter().sum::<f32>() / n;
        if self.turning || self.bench.is_some() {
            ui.label(format!(
                "{avg:.1} ms per frame ({:.0} FPS)",
                1e3 / avg.max(1e-3)
            ));
        } else {
            ui.weak("Draws only when something changes.");
        }
        if let Some((_, drawn)) = &self.picture {
            ui.label(format!("{} links drawn", drawn.settings.links_drawn()));
        }
        if let Some(ms) = self.gpu_ms {
            ui.label(format!("{ms:.2} ms on the GPU"));
        }
        if let Some(d) = &self.dataset {
            ui.label(format!("{:.0} ms to generate", d.build_ms));
        }
        ui.weak(&self.machine);
        match &self.bench {
            Some(b) => {
                ui.label(b.progress());
            }
            None => {
                let ready = self.dataset.is_some() && !self.busy();
                if ui
                    .add_enabled(ready, egui::Button::new("Measure (1 minute)"))
                    .clicked()
                {
                    self.select(None);
                    self.hovered = None;
                    self.report = None;
                    self.bench = Some(Bench::new());
                }
            }
        }
    }

    /// Details of the selected node, with links to its neighbours.
    fn selection(&mut self, ui: &mut egui::Ui) {
        let (Some(node), Some(d)) = (self.selected, &self.dataset) else {
            ui.weak("Click a node to see its links.");
            return;
        };
        let g = &d.network.graph;
        let community = d.network.community[node as usize];
        ui.horizontal(|ui| {
            swatch(ui, community);
            ui.strong(format!("Node {node}"));
            ui.label(format!("community {community}"));
        });
        let mut go = None;
        // End 0 of a link is its source, end 1 its target.
        for (title, links, far_end) in [
            ("Links to", g.outgoing(node), 1),
            ("Linked from", g.incoming(node), 0),
        ] {
            egui::CollapsingHeader::new(format!("{title} ({})", links.len()))
                .id_salt(title)
                .default_open(true)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(title)
                        .max_height(110.0)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for &id in links.iter().take(MAX_LISTED) {
                                    let other = g.links()[id as usize][far_end];
                                    if ui.link(other.to_string()).clicked() {
                                        go = Some(other);
                                    }
                                }
                                if links.len() > MAX_LISTED {
                                    ui.weak(format!("and {} more", links.len() - MAX_LISTED));
                                }
                            });
                        });
                });
        }
        if let Some(node) = go {
            let [x, y, z, _] = d.network.positions[node as usize];
            self.camera.focus = Vec3::new(x, y, z);
            self.select(Some(node));
        }
    }

    /// The 3D view: camera, picture, pointer and legend.
    fn view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let ratio = ctx.pixels_per_point();
        let size = [rect.width(), rect.height()].map(|v| (v * ratio).round() as u32);
        if size.contains(&0) {
            return;
        }
        if self.bench.is_none() {
            self.move_camera(&ctx, &response, rect);
        }

        let total = self.dataset.as_ref().map_or(0, |d| d.draw_links.len());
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
            self.point(&painter, &response, rect, input);
        }
        self.legend(ui, rect);
    }

    /// While the view moves, lower the number of links to what stays smooth.
    fn with_detail(&mut self, ctx: &egui::Context, wanted: FrameInput) -> FrameInput {
        let moved = self
            .wanted
            .is_some_and(|before| before.camera != wanted.camera);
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
                self.camera.pan(drag, rect.height());
            }
        }
        if r.hovered() {
            let (scroll, pinch) = ctx.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            self.camera.zoom((scroll * 0.004).exp() * pinch);
        }
        // Not while typing a number into the panel.
        if !ctx.egui_wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::F)) {
                self.fit(rect.aspect_ratio());
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.select(None);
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
            self.select(self.hovered);
            ctx.request_repaint();
        }
        if let (Some(n), Some(d)) = (self.hovered, &self.dataset) {
            let [x, y, z, _] = d.network.positions[n as usize];
            let size = Vec2::new(rect.width(), rect.height());
            // Drawn here rather than by the renderer, so pointing at nodes
            // doesn't redraw the whole network.
            if let Some((at, scale)) = self.camera.to_screen(Vec3::new(x, y, z), size) {
                let radius = d.styles[n as usize].radius * self.settings.node_scale * scale;
                let centre = rect.min + egui::vec2(at.x, at.y);
                let ring = egui::Stroke::new(1.5, egui::Color32::WHITE);
                painter.circle_stroke(centre, radius.max(4.0) + 1.5, ring);
            }
            let g = &d.network.graph;
            let community = d.network.community[n as usize];
            let links = g.outgoing(n).len() + g.incoming(n).len();
            let text = format!("Node {n}\ncommunity {community}\n{links} links");
            r.clone().on_hover_text_at_pointer(text);
        }
    }

    /// What the colours mean, and how to move around.
    fn legend(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(d) = &self.dataset else { return };
        let communities = d.network.community.last().map_or(0, |c| c + 1);
        // Floats in the corner, with a backing so it's readable over the network.
        egui::Area::new(egui::Id::unique("legend"))
            .fixed_pos(rect.left_bottom() + egui::vec2(12.0, -12.0))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Community");
                        for c in 0..communities.min(COLORS.len() as u32) {
                            swatch(ui, c);
                            ui.label(c.to_string());
                        }
                        if communities > COLORS.len() as u32 {
                            swatch(ui, COLORS.len() as u32);
                            ui.label("others");
                        }
                    });
                    ui.label("Drag to orbit, right-drag or Shift-drag to pan");
                    ui.label("Scroll to zoom, F to fit, Esc to clear the selection");
                });
            });
    }
}

/// egui's own fonts, with the fixed-width one used for all text.
fn monospaced() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let fixed = fonts.families[&egui::FontFamily::Monospace].clone();
    fonts.families.insert(egui::FontFamily::Proportional, fixed);
    fonts
}

/// A dot in a community's colour.
fn swatch(ui: &mut egui::Ui, community: u32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    let [r, g, b] = color_of(community);
    ui.painter()
        .circle_filled(rect.center(), 5.0, egui::Color32::from_rgb(r, g, b));
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        if self.frames_ms.len() == 60 {
            self.frames_ms.pop_front();
        }
        self.frames_ms.push_back(dt * 1e3);

        self.receive_dataset();
        self.renderer.update(&self.gpu.device);
        let gpu_ms = self.renderer.take_gpu_ms();
        self.gpu_ms = gpu_ms.or(self.gpu_ms);
        self.step_bench(&ctx, gpu_ms);

        // Measuring a fixed scene runs as fast as it can.
        let full_speed = self.bench.as_ref().is_some_and(|b| !b.is_automatic());
        let mut surface = egui_wgpu::SurfaceConfig::LOW_LATENCY;
        if !self.vsync || full_speed {
            surface.present_mode = wgpu::PresentMode::AutoNoVsync;
        }
        frame.set_wgpu_surface_config(surface);
        if self.turning {
            // After a pause (a hidden window, say) carry on, don't jump.
            self.camera.yaw += TURN_SPEED * dt.min(0.1);
        }

        egui::Panel::left("controls")
            .default_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.panel(ui));
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.view(ui));

        let mut open = true;
        if let Some(report) = &self.report {
            egui::Window::new("Drawing speed")
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.monospace(report);
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(report.clone());
                    }
                });
        }
        if !open {
            self.report = None;
        }
        if self.turning || self.bench.is_some() {
            ctx.request_repaint();
        }
    }
}
