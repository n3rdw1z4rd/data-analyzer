//! What the panels and the inspector about a node have in them.

use da_core::Kind;
use da_core::sample::MOST_ROWS;
use eframe::egui;

use super::{App, linkers};
use crate::bench::Bench;
use crate::dataset::Source;
use crate::pins::Spot;
use crate::table::About;

/// Room for the × in a corner.
pub(super) const CORNER: f32 = 22.0;
/// Linked nodes listed for a selection; the rest are counted.
const MAX_LISTED: usize = 200;

impl App {
    /// What was recognized in each column.
    pub(super) fn about_columns(&self) -> Vec<About> {
        let Some(d) = &self.dataset else {
            return Vec::new();
        };
        let columns = d.network.columns.iter().zip(&d.summaries).enumerate();
        let about = columns.map(|(i, (column, s))| {
            let mut kind = match s.kind {
                Kind::Number => "number",
                Kind::Time => "date",
                Kind::Category => "category",
                Kind::Text => "text",
            };
            if d.coordinates.is_some_and(|(lat, lon)| i == lat || i == lon) {
                kind = "place";
            }
            let mut about = format!("{}\n{kind}, {} different", column.name, s.distinct);
            let missing = column.values.len() - s.known;
            if missing > 0 {
                about += &format!(", {missing} missing");
            }
            let maker = d.made_by(&column.name);
            if let Some(maker) = maker {
                about += &format!("\nmade by {maker}");
            }
            About { text: about, maker }
        });
        about.collect()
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

    /// Everything about the selected node, with links to its neighbors.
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
        // End 0 of a link is its source, end 1 its target.
        let (to, back) = (g.outgoing(node), g.incoming(node));
        for (i, part) in d.parts.iter().enumerate() {
            let far = |ids: &[u32], end: usize| {
                let ids = ids.iter().map(|&id| id as usize);
                let ids = ids.filter(|id| part.links.contains(id));
                ids.map(|id| g.links()[id][end]).collect::<Vec<u32>>()
            };
            let (to, back) = (far(to, 1), far(back, 0));
            if to.is_empty() && back.is_empty() {
                continue;
            }
            // Which tool they're from.
            ui.add_space(4.0);
            ui.strong(linkers::describe(&part.making.linker))
                .on_hover_text("The tool in the node graph that makes these links");
            let lists = match part.making.linker.has_direction(d.own.undirected) {
                true => vec![("Links to", to), ("Linked from", back)],
                false => vec![("Linked with", [to, back].concat())],
            };
            for (title, links) in lists {
                if links.is_empty() {
                    continue;
                }
                egui::CollapsingHeader::new(format!("{title} ({})", links.len()))
                    .id_salt((title, i))
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt((title, i))
                            .max_height(130.0)
                            .show(ui, |ui| {
                                for &other in links.iter().take(MAX_LISTED) {
                                    if ui.link(&names[other as usize]).clicked() {
                                        go = Some(other);
                                    }
                                }
                                if links.len() > MAX_LISTED {
                                    let more = links.len() - MAX_LISTED;
                                    ui.weak(format!("and {more} more"));
                                }
                            });
                    });
            }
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

    /// Making up rows, to try things on.
    pub(super) fn sample_section(&mut self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(!self.busy(), |ui| {
            let sample = &mut self.sample;
            egui::Grid::new("sample").num_columns(2).show(ui, |ui| {
                ui.label("Rows");
                let rows = egui::DragValue::new(&mut sample.rows);
                ui.add(rows.range(1..=MOST_ROWS).speed(50));
                ui.end_row();
                ui.label("Seed");
                ui.add(egui::DragValue::new(&mut sample.seed))
                    .on_hover_text("The same seed always gives the same rows");
                ui.end_row();
            });
            if ui.button("Generate").clicked() {
                let source = Source::Sample(self.sample.clone());
                self.load(&ui.ctx().clone(), source);
                self.window = None;
            }
        });
    }
}

/// The small × that closes or takes out something. The same everywhere. Returns whether
/// it was clicked.
pub(super) fn close_button(ui: &mut egui::Ui, hint: &str) -> bool {
    ui.small_button("×").on_hover_text(hint).clicked()
}

/// A [`close_button`] in the top right corner of what's in `area`. It takes no room
/// itself, so leave [`CORNER`] free there.
pub(super) fn corner_button(ui: &mut egui::Ui, area: egui::Rect, hint: &str) -> bool {
    let size = egui::vec2(CORNER, ui.spacing().interact_size.y);
    let corner = egui::Rect::from_min_size(area.right_top() - egui::vec2(size.x, 0.0), size);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(corner).layout(layout));
    close_button(&mut ui, hint)
}

/// A title with a [`close_button`] at the right end of its line.
pub(super) fn closing_title(ui: &mut egui::Ui, title: &str, hint: &str) -> bool {
    let area = ui.available_rect_before_wrap();
    ui.horizontal(|ui| {
        ui.set_max_width(area.width() - CORNER);
        ui.set_min_height(ui.spacing().interact_size.y);
        ui.add(egui::Label::new(egui::RichText::new(title).strong()).truncate());
    });
    corner_button(ui, area, hint)
}

/// The main list of an analysis, as tall as there's room for.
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
