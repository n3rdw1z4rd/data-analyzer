//! The controls on the left.

use da_core::{Kind, Values};
use da_io::Rows;
use eframe::egui;

use super::App;
use super::rule::with_commas;
use crate::bench::Bench;
use crate::colour::swatch;
use crate::dataset::{Arrangement, Source};

/// Linked nodes listed for a selection; the rest are counted.
const MAX_LISTED: usize = 200;

/// A part of the panel that can be folded away.
fn section(ui: &mut egui::Ui, title: &str, contents: impl FnOnce(&mut egui::Ui)) {
    egui::CollapsingHeader::new(egui::RichText::new(title).heading())
        .default_open(true)
        .show_unindented(ui, contents);
    ui.separator();
}

impl App {
    /// All the controls, from top to bottom.
    pub(super) fn panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        self.network_section(ui);
        ui.separator();
        if self.dataset.as_ref().is_some_and(|d| d.files.is_some()) {
            section(ui, "Files", |ui| self.files_section(ui));
        }
        section(ui, "View", |ui| self.view_section(ui));
        if self.dataset.as_ref().is_some_and(|d| d.versions.is_some()) {
            section(ui, "Compare", |ui| self.compare_section(ui));
        }
        section(ui, "Pins", |ui| self.pins_section(ui));
        section(ui, "Communities", |ui| self.communities_section(ui));
        section(ui, "Key nodes", |ui| self.keys_section(ui));
        section(ui, "Odd ones out", |ui| self.odd_section(ui));
        section(ui, "Dependencies", |ui| self.layers_section(ui));
        section(ui, "Axes", |ui| {
            ui.add_enabled_ui(!self.busy(), |ui| self.axes_section(ui));
        });
        egui::CollapsingHeader::new("Columns").show(ui, |ui| self.columns_section(ui));
        egui::CollapsingHeader::new("Speed")
            .default_open(self.bench.is_some())
            .show(ui, |ui| self.speed_section(ui));
        egui::CollapsingHeader::new("Generate a sample").show(ui, |ui| self.sample_section(ui));
    }

    /// What's open, and opening, saving and laying out.
    fn network_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let title = self.dataset.as_ref().map_or("", |d| d.title.as_str());
        ui.add(egui::Label::new(egui::RichText::new(title).heading()).wrap());
        if let Some(d) = &self.dataset {
            let (nodes, links) = (d.node_count(), d.draw_links.len());
            ui.weak(format!("{nodes} nodes, {links} links"));
        }
        ui.add_enabled_ui(!self.busy(), |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open…").clicked() {
                    self.choose_file(&ctx);
                }
                let hint = "A repository, with its files as nodes";
                if ui.button("Folder…").on_hover_text(hint).clicked() {
                    self.choose_folder(&ctx);
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    self.save(&ctx, false);
                }
                if ui.button("Save as…").clicked() {
                    self.save(&ctx, true);
                }
            });
        });
        match &self.layout {
            Some(job) => {
                ui.horizontal(|ui| {
                    let bar = egui::ProgressBar::new(job.progress()).text("Laying out");
                    ui.add(bar.desired_width(180.0));
                    if ui.button("Stop").clicked() {
                        job.stop();
                    }
                });
            }
            None => self.arrange_buttons(ui),
        }
        self.made_links(ui);
        self.table_choice(ui);
        self.history_button(ui);
        let doing = match (&self.loading, &self.saving) {
            (Some(_), _) => Some("Opening"),
            (_, Some(_)) => Some("Saving"),
            _ => None,
        };
        if let Some(doing) = doing {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(doing);
            });
        }
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if let Some(m) = &self.message {
            ui.weak(m);
        }
        let problems = self.dataset.as_ref().map(|d| &d.problems);
        if let Some(p) = problems.filter(|p| p.count > 0) {
            let title = egui::RichText::new(format!("{} to check", p.count))
                .color(ui.visuals().warn_fg_color);
            egui::CollapsingHeader::new(title)
                .id_salt("problems")
                .show(ui, |ui| {
                    for message in &p.messages {
                        ui.label(message);
                    }
                    if p.count > p.messages.len() {
                        ui.weak(format!("and {} more", p.count - p.messages.len()));
                    }
                });
        }
    }

    /// Ways to decide where nodes go.
    fn arrange_buttons(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let (has_links, has_places) = (!d.draw_links.is_empty(), d.coordinates.is_some());
        let has_folders = d.files.is_some();
        let (arrangement, hidden) = (d.arrangement, d.missing_count());
        ui.add_enabled_ui(!self.busy(), |ui| {
            ui.horizontal(|ui| {
                let hint = "Places linked nodes near each other, using only the links";
                if has_links && ui.button("Lay out by links").on_hover_text(hint).clicked() {
                    self.arrange_by_links(&ui.ctx().clone());
                }
                let hint = "Keeps files together with others from the same folder";
                if has_folders && ui.button("By folder").on_hover_text(hint).clicked() {
                    self.arrange_in_folders();
                }
                let hint = "Places nodes by their latitude and longitude";
                if has_places && ui.button("Put on a globe").on_hover_text(hint).clicked() {
                    self.arrange_on_globe();
                }
            });
        });
        if hidden > 0 {
            let warning = match hidden {
                1 => "1 node has no value to place it by, so it's hidden".to_string(),
                _ => format!("{hidden} nodes have no value to place them by, so they're hidden"),
            };
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        if arrangement == Arrangement::Scattered {
            ui.weak("There are no links or coordinates, so nodes are scattered at random.");
        }
    }

    /// For tables, what each row is. Changing it reads the file again.
    fn table_choice(&mut self, ui: &mut egui::Ui) {
        let Some((path, rows)) = self.dataset.as_ref().and_then(|d| d.table.clone()) else {
            return;
        };
        let word = |rows| match rows {
            Rows::Links => "a link",
            Rows::Nodes => "a node",
        };
        let mut chosen = rows;
        ui.add_enabled_ui(!self.busy(), |ui| {
            egui::ComboBox::from_label("each row is")
                .selected_text(word(rows))
                .show_ui(ui, |ui| {
                    for choice in [Rows::Links, Rows::Nodes] {
                        ui.selectable_value(&mut chosen, choice, word(choice));
                    }
                });
        });
        if chosen != rows {
            self.load(&ui.ctx().clone(), Source::Table(path, chosen));
        }
    }

    /// What was recognised in each column.
    fn columns_section(&self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        for (i, (column, s)) in d.network.columns.iter().zip(&d.summaries).enumerate() {
            let mut kind = match s.kind {
                Kind::Number => "number",
                Kind::Time => "date",
                Kind::Category => "category",
                Kind::Text => "text",
            };
            if d.coordinates.is_some_and(|(lat, lon)| i == lat || i == lon) {
                kind = "place";
            }
            let missing = column.values.len() - s.known;
            let mut about = format!("{kind}, {} different", s.distinct);
            if missing > 0 {
                about += &format!(", {missing} missing");
            }
            ui.label(&column.name);
            ui.weak(format!("  {about}"));
        }
    }

    /// How the network is drawn.
    fn view_section(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(self.bench.is_none(), |ui| {
            self.colour_choice(ui);
            self.size_choice(ui);
            self.unlinked_choice(ui);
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
            ui.checkbox(&mut self.show_table, "Table");
            ui.checkbox(&mut self.show_names, "Names").on_hover_text(
                "Names of the largest nodes, what a search finds, or the selection's neighbours",
            );
            ui.checkbox(&mut self.auto_frame, "Frame the selection")
                .on_hover_text("Moves to show a selected node with its direct connections");
            ui.checkbox(&mut s.smooth, "Smooth edges");
            ui.checkbox(&mut self.fewer_when_moving, "Fewer links while moving")
                .on_hover_text("Keeps movement smooth. All links come back when it stops.");
            ui.checkbox(&mut self.turning, "Orbit by itself");
            ui.checkbox(&mut self.vsync, "Match the display's refresh rate");
        });
    }

    /// Which number decides the nodes' sizes.
    fn size_choice(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.dataset else { return };
        let columns = &d.network.columns;
        let mut chosen = d.size_by;
        let shown = chosen.map_or("links", |c| &columns[c].name);
        egui::ComboBox::from_label("size by")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, None, "links");
                for (i, column) in columns.iter().enumerate() {
                    if matches!(column.values, Values::Number(_)) {
                        ui.selectable_value(&mut chosen, Some(i), &column.name);
                    }
                }
            });
        if chosen != d.size_by {
            d.size_by = chosen;
            d.resize();
            self.recolour();
        }
    }

    /// Whether to show nodes without links, if there are nodes of both kinds.
    fn unlinked_choice(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        if d.unlinked == 0 || d.draw_links.is_empty() {
            return;
        }
        let mut hide = d.hides_unlinked();
        let title = format!("Hide {} without links", with_commas(d.unlinked as u64));
        let hint = "Also keeps them out of the way when laying out by links";
        let choice = ui.add_enabled(!self.busy(), egui::Checkbox::new(&mut hide, title));
        if choice.on_hover_text(hint).changed() {
            self.hide_unlinked(&ui.ctx().clone(), hide);
        }
    }

    /// Which detail decides the nodes' colours.
    fn colour_choice(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let columns = &d.network.columns;
        // Either what's different between versions, or a column.
        let now = (self.colouring.by_change, self.colouring.column);
        let mut chosen = now;
        let shown = match chosen {
            (true, _) => "what's different",
            (_, Some(c)) => &columns[c].name,
            (_, None) => "nothing",
        };
        egui::ComboBox::from_label("colour by")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if d.compared().is_some() {
                    ui.selectable_value(&mut chosen, (true, None), "what's different");
                }
                ui.selectable_value(&mut chosen, (false, None), "nothing");
                for (i, column) in columns.iter().enumerate() {
                    if matches!(column.values, Values::Text(_)) {
                        ui.selectable_value(&mut chosen, (false, Some(i)), &column.name);
                    }
                }
            });
        if chosen != now {
            self.colouring = match chosen {
                (true, _) => d.colouring_by_change(),
                (false, column) => d.colouring(column),
            };
            self.recolour();
        }
    }

    /// Details of the selected node, with links to its neighbours.
    pub(super) fn selection_section(&mut self, ui: &mut egui::Ui) {
        let (Some(node), Some(d)) = (self.selected, &self.dataset) else {
            ui.weak("Click a node, or a row in the table.");
            return;
        };
        let names = &d.network.names;
        ui.horizontal(|ui| {
            swatch(ui, self.colouring.of(node));
            let name = egui::RichText::new(&names[node as usize]).strong();
            ui.add(egui::Label::new(name).wrap());
        });
        self.node_pins(ui, node);
        let Some(d) = &self.dataset else { return };
        if let Some(v) = &d.versions {
            ui.weak(v.describe_stays(node));
        }
        if d.absent[node as usize] {
            ui.colored_label(ui.visuals().warn_fg_color, "It isn't in this version.");
        } else if d.hides_unlinked() && d.network.degree(node) == 0 {
            ui.weak("It has no links, so it isn't shown.");
        } else if d.missing[node as usize] {
            ui.weak("It has no value to place it by, so it isn't shown.");
        }
        self.node_change(ui, node);
        if self.timeline.as_ref().is_some_and(|t| !t.shows(node)) {
            ui.weak("It isn't shown at this moment.");
        }
        let keys = d.keys.as_ref().filter(|k| !k.outdated);
        if let Some(about) = keys.and_then(|k| k.about(&d.network, node)) {
            ui.label(about);
        }
        self.node_layer(ui, node);
        self.node_odd(ui, node);
        self.details(ui, node);
        // Clicking a match may have selected another.
        let Some(d) = self
            .dataset
            .as_ref()
            .filter(|_| self.selected == Some(node))
        else {
            return;
        };
        if d.files.is_some() {
            self.file_links(ui, node);
            return;
        }
        let (g, names) = (&d.network.graph, &d.network.names);
        if g.links().is_empty() {
            return;
        }
        let mut go = None;
        // Links from a rule have no direction.
        let from = d.rule.as_ref().map_or(g.links().len(), |r| r.from);
        // End 0 of a link is its source, end 1 its target.
        let far = |ids: &[u32], end: usize, is_made: bool| {
            let ids = ids.iter().filter(|&&id| (id as usize >= from) == is_made);
            ids.map(|&id| g.links()[id as usize][end])
                .collect::<Vec<u32>>()
        };
        let (to, back) = (g.outgoing(node), g.incoming(node));
        let made = [far(to, 1, true), far(back, 0, true)].concat();
        for (title, links) in [
            ("Links to", far(to, 1, false)),
            ("Linked from", far(back, 0, false)),
            ("Linked by your rule", made),
        ] {
            if links.is_empty() {
                continue;
            }
            egui::CollapsingHeader::new(format!("{title} ({})", links.len()))
                .id_salt(title)
                .default_open(true)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(title)
                        .max_height(130.0)
                        .show(ui, |ui| {
                            for &other in links.iter().take(MAX_LISTED) {
                                if ui.link(&names[other as usize]).clicked() {
                                    go = Some(other);
                                }
                            }
                            if links.len() > MAX_LISTED {
                                ui.weak(format!("and {} more", links.len() - MAX_LISTED));
                            }
                        });
                });
        }
        if let Some(node) = go {
            self.go_to(node);
            if let Some(table) = &mut self.table {
                table.scroll_to(node);
            }
        }
    }

    /// How fast it's drawing, and measuring that properly.
    fn speed_section(&mut self, ui: &mut egui::Ui) {
        let n = self.frames_ms.len().max(1) as f32;
        let avg = self.frames_ms.iter().sum::<f32>() / n;
        if self.turning || self.bench.is_some() {
            let fps = 1e3 / avg.max(1e-3);
            ui.label(format!("{avg:.1} ms per frame ({fps:.0} FPS)"));
        } else {
            ui.weak("Draws only when something changes.");
        }
        if let Some((_, drawn)) = &self.picture {
            ui.label(format!("{} links drawn", drawn.settings.links_drawn()));
        }
        if let Some(ms) = self.gpu_ms {
            ui.label(format!("{ms:.2} ms on the GPU"));
        }
        ui.weak(&self.machine);
        if let Some(b) = &self.bench {
            ui.label(b.progress());
            return;
        }
        let ready = self.dataset.is_some() && self.layout.is_none() && !self.busy();
        let button = egui::Button::new("Measure (1 minute)");
        if ui.add_enabled(ready, button).clicked() {
            self.select(None);
            self.hovered = None;
            self.report = None;
            self.bench = Some(Bench::new());
        }
    }

    /// Making a network up, to try things on.
    fn sample_section(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(!self.busy(), |ui| {
            let p = &mut self.planted;
            egui::Grid::new("sample").num_columns(2).show(ui, |ui| {
                ui.label("Nodes");
                let nodes = egui::DragValue::new(&mut p.nodes);
                ui.add(nodes.range(1..=1_000_000).speed(500));
                ui.end_row();
                ui.label("Links");
                let links = egui::DragValue::new(&mut p.links);
                ui.add(links.range(0..=5_000_000).speed(2_000));
                ui.end_row();
                ui.label("Communities");
                ui.add(egui::DragValue::new(&mut p.communities).range(1..=1_000));
                ui.end_row();
                ui.label("Seed");
                ui.add(egui::DragValue::new(&mut p.seed));
                ui.end_row();
            });
            if ui.button("Generate").clicked() {
                let source = Source::Generate(self.planted.clone());
                self.load(&ui.ctx().clone(), source);
            }
        });
    }
}
/// A list in a panel that scrolls both ways, so that long names can be read.
pub(super) fn list(ui: &mut egui::Ui, id: &str, height: f32, lines: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::both()
        .id_salt(id)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            lines(ui);
            // Or the sideways scroll bar would cover the last line.
            ui.add_space(8.0);
        });
}
