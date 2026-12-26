//! What the panels and the card about a node have in them.

use da_core::{Kind, Values};
use da_io::Rows;
use eframe::egui;

use super::App;
use super::rule::with_commas;
use crate::bench::Bench;
use crate::dataset::{Arrangement, Source};
use crate::pins::Spot;

/// Linked nodes listed for a selection; the rest are counted.
const MAX_LISTED: usize = 200;

impl App {
    /// What's open, and what's in it.
    pub(super) fn network_section(&mut self, ui: &mut egui::Ui) {
        let title = self.dataset.as_ref().map_or("", |d| d.title.as_str());
        ui.add(egui::Label::new(egui::RichText::new(title).strong()).wrap());
        self.table_choice(ui);
        self.history_button(ui);
        self.made_links(ui);
        let Some(d) = &self.dataset else { return };
        if d.arrangement == Arrangement::Scattered {
            ui.weak("There are no links or coordinates, so nodes are scattered at random.");
        }
        let p = &d.problems;
        if p.count > 0 {
            ui.add_space(6.0);
            let title = format!("{} to check", p.count);
            ui.colored_label(ui.visuals().warn_fg_color, title);
            for message in &p.messages {
                ui.label(message);
            }
            if p.count > p.messages.len() {
                ui.weak(format!("and {} more", p.count - p.messages.len()));
            }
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
            ui.label("Each row is");
            egui::ComboBox::from_id_salt("each row is")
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
    pub(super) fn columns_section(&self, ui: &mut egui::Ui) {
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
            ui.label(egui::RichText::new(&column.name).strong());
            ui.weak(format!("  {about}"));
        }
    }

    /// How the network is drawn.
    pub(super) fn view_section(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(self.bench.is_none(), |ui| {
            let s = &mut self.settings;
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
            ui.checkbox(&mut self.vsync, "Match the display's refresh rate");
        });
    }

    /// Which number decides the nodes' sizes.
    pub(super) fn size_choice(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &mut self.dataset else { return };
        let columns = &d.network.columns;
        let mut chosen = d.size_by;
        let shown = chosen.map_or("links", |c| &columns[c].name);
        ui.label("Size by");
        egui::ComboBox::from_id_salt("size by")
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
    pub(super) fn unlinked_choice(&mut self, ui: &mut egui::Ui) {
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
    pub(super) fn colour_choice(&mut self, ui: &mut egui::Ui) {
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
        ui.label("Colour by");
        egui::ComboBox::from_id_salt("colour by")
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

    /// Say why a node can't be seen, if it can't.
    pub(super) fn why_hidden(&self, ui: &mut egui::Ui, node: u32) {
        let Some(d) = &self.dataset else { return };
        if d.absent[node as usize] {
            ui.colored_label(ui.visuals().warn_fg_color, "It isn't in this version.");
        } else if d.hides_unlinked() && d.network.degree(node) == 0 {
            ui.weak("It has no links, so it isn't shown.");
        } else if d.missing[node as usize] {
            ui.weak("It has no value to place it by, so it isn't shown.");
        }
        if self.timeline.as_ref().is_some_and(|t| !t.shows(node)) {
            ui.weak("It isn't shown at this moment.");
        }
    }

    /// Everything about the selected node, with links to its neighbours.
    pub(super) fn selection_section(&mut self, ui: &mut egui::Ui, node: u32) {
        self.pins_on(ui, Spot::Node(node));
        let Some(d) = &self.dataset else { return };
        if let Some(v) = d.several_versions() {
            ui.weak(v.describe_stays(node));
        }
        self.why_hidden(ui, node);
        self.node_change(ui, node);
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
        let mut lists = vec![
            ("Links to", far(to, 1, false)),
            ("Linked from", far(back, 0, false)),
        ];
        if !d.has_direction() {
            let both = lists.drain(..).flat_map(|(_, links)| links).collect();
            lists.push(("Linked with", both));
        }
        lists.push(("Linked by your rule", made));
        for (title, links) in lists {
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
    pub(super) fn speed_section(&mut self, ui: &mut egui::Ui) {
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
    pub(super) fn sample_section(&mut self, ui: &mut egui::Ui) {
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

/// The main list of a tool, as tall as there's room for.
pub(super) fn tall_list(ui: &mut egui::Ui, id: &str, lines: impl FnOnce(&mut egui::Ui)) {
    // What can be seen of the panel below here, less room for a button.
    let room = ui.clip_rect().bottom() - ui.cursor().top() - 60.0;
    list(ui, id, room.max(200.0), lines);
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

/// What a list says about something: fainter if a search or the node graph leaves it
/// out.
pub(super) fn line(title: impl Into<String>, stands_out: bool) -> egui::RichText {
    let text = egui::RichText::new(title);
    if stands_out { text } else { text.weak() }
}
