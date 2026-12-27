//! The table of nodes: search it, sort it, and click a row to go there, or several to
//! select them.

use std::cmp::Ordering;

use da_core::{Network, Values};
use eframe::egui;
use egui_extras::{Column, TableBuilder};

/// What the rows are sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Name,
    LinksOut,
    LinksIn,
    /// All of them, in and out.
    Links,
    /// One of the network's columns.
    Detail(usize),
}

/// How strongly a row has the colour of its node, out of 255: enough to see, and faint
/// enough to read.
const TINT: u8 = 36;

/// The table's state between frames.
pub struct Table {
    /// What to look for in names and details. Upper and lower case are the same.
    pub search: String,
    /// Put the cursor in the search box next frame.
    pub focus_search: bool,
    /// Whether each node isn't in the version being looked at, and so isn't listed.
    /// Empty if all are.
    pub absent: Vec<bool>,
    /// Whether each node passes the node graph. Empty if all do.
    pub passes: Vec<bool>,
    sort: Key,
    descending: bool,
    /// Whether links have no direction that means anything.
    is_two_way: bool,
    /// The nodes to show, in order.
    rows: Vec<u32>,
    /// For each node, whether the search found it. Empty without a search.
    found: Vec<bool>,
    /// Scroll to this row next frame.
    scroll_to: Option<usize>,
    /// The node clicked last without Shift, where a range begins.
    last: Option<u32>,
    /// What the names are called, such as "id".
    pub names_title: String,
}

/// Something to know about a column.
pub struct About {
    /// For pointing at its heading.
    pub text: String,
    /// The box that made it. `None` if it's in the data.
    pub maker: Option<&'static str>,
}

/// What happened in the table this frame.
#[derive(Default)]
pub struct Events {
    /// Go to this node.
    pub go_to: Option<u32>,
    /// Add this node to the selection, or take it out.
    pub toggle: Option<u32>,
    /// Select these nodes instead of what was selected.
    pub select: Option<Vec<u32>>,
    /// The search now finds different nodes.
    pub search_changed: bool,
}

impl Table {
    /// A table of every node, busiest first. Links that `is_two_way` are counted
    /// without telling in from out.
    pub fn new(network: &Network, is_two_way: bool) -> Self {
        let mut table = Self {
            search: String::new(),
            focus_search: false,
            absent: Vec::new(),
            passes: Vec::new(),
            sort: if is_two_way { Key::Links } else { Key::LinksIn },
            descending: true,
            is_two_way,
            rows: Vec::new(),
            found: Vec::new(),
            scroll_to: None,
            last: None,
            names_title: "name".into(),
        };
        table.update(network);
        table
    }

    /// The nodes have other links now. Keeps the search, and the order if it can.
    pub fn links_changed(&mut self, network: &Network, is_two_way: bool) {
        let by_links = matches!(self.sort, Key::Links | Key::LinksIn | Key::LinksOut);
        if by_links && self.is_two_way != is_two_way {
            self.sort = if is_two_way { Key::Links } else { Key::LinksIn };
        }
        self.is_two_way = is_two_way;
        self.update(network);
    }

    /// Some columns were taken out. `moved` says where each one is now. Follow it up with
    /// [`Self::update`].
    pub fn columns_moved(&mut self, moved: &[Option<usize>]) {
        if let Key::Detail(column) = self.sort {
            self.sort = moved[column].map_or(Key::Name, Key::Detail);
        }
    }

    /// Whether a node should stand out: everything does without a search.
    pub fn finds(&self, node: u32) -> bool {
        self.found.get(node as usize).copied().unwrap_or(true)
    }

    /// The nodes shown, in order.
    pub fn rows(&self) -> &[u32] {
        &self.rows
    }

    /// Whether something is being searched for.
    pub fn is_searching(&self) -> bool {
        !self.found.is_empty()
    }

    /// Bring a node's row into view.
    pub fn scroll_to(&mut self, node: u32) {
        self.scroll_to = self.rows.iter().position(|&n| n == node);
    }

    /// The nodes in all rows from the one clicked last, or `selected`, to `node`.
    fn range_to(&self, node: u32, selected: &[u32]) -> Vec<u32> {
        let row = |node: u32| self.rows.iter().position(|&n| n == node);
        let from = self.last.or(selected.first().copied()).and_then(row);
        let Some(to) = row(node) else {
            return Vec::new();
        };
        // The search may have left out where it began.
        let from = from.unwrap_or(to);
        self.rows[from.min(to)..=from.max(to)].to_vec()
    }

    /// Search and sort again.
    pub fn update(&mut self, network: &Network) {
        let wanted = self.search.trim().to_lowercase();
        let nodes = 0..network.graph.node_count();
        self.found.clear();
        if !wanted.is_empty() {
            let has = |text: &str| text.to_lowercase().contains(&wanted);
            self.found.extend(nodes.clone().map(|n| {
                has(&network.names[n as usize])
                    || network.columns.iter().any(|c| match &c.values {
                        Values::Text(values) => has(&values[n as usize]),
                        // Dates are searched as they're shown: "1997-03-13".
                        Values::Time(_) => has(&c.values.show(n)),
                        Values::Number(_) => false,
                    })
            }));
        }
        if !self.passes.is_empty() {
            self.found = nodes
                .clone()
                .map(|n| self.finds(n) && self.passes[n as usize])
                .collect();
        }
        let is_there = |n: u32| !self.absent.get(n as usize).is_some_and(|absent| *absent);
        self.rows = nodes.filter(|&n| self.finds(n) && is_there(n)).collect();
        let (sort, descending) = (self.sort, self.descending);
        // Rust: a stable sort, so equal rows keep their order from the file.
        self.rows.sort_by(|&a, &b| {
            let order = compare(network, sort, a, b);
            if descending { order.reverse() } else { order }
        });
    }

    /// Sort by `key`, or turn the order around if it already is.
    fn sort_by(&mut self, key: Key) {
        // Numbers are most interesting from the top, words from A.
        let descending = matches!(key, Key::Links | Key::LinksIn | Key::LinksOut);
        self.descending = if self.sort == key {
            !self.descending
        } else {
            descending
        };
        self.sort = key;
    }

    /// Draw it. `selected` nodes are in order. `lead` draws whatever goes before the
    /// search box.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        network: &Network,
        selected: &[u32],
        about: &[About],
        // The colour of a node in the 3D view.
        colour_of: impl Fn(u32) -> [u8; 3],
        // Puts what's at the top of the table there, after the tabs.
        bar: impl FnOnce(&mut egui::Ui, &mut dyn FnMut(&mut egui::Ui)),
    ) -> Events {
        let mut events = Events::default();
        bar(ui, &mut |ui| {
            ui.label("Search");
            let input = egui::TextEdit::singleline(&mut self.search)
                .hint_text("names and details")
                .desired_width(260.0);
            let response = ui.add(input);
            if std::mem::take(&mut self.focus_search) {
                response.request_focus();
            }
            events.search_changed = response.changed();
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if response.lost_focus() && enter {
                events.go_to = self.rows.first().copied();
            }
            if !self.search.is_empty() && ui.button("Clear").clicked() {
                self.search.clear();
                events.search_changed = true;
            }
            ui.weak(format!(
                "{} of {} nodes",
                self.rows.len(),
                network.names.len() - self.absent.iter().filter(|a| **a).count()
            ));
        });
        if events.search_changed {
            self.update(network);
            // Enter pressed in the same frame should go to a node that's shown.
            events.go_to = events.go_to.and(self.rows.first().copied());
        }
        ui.add_space(4.0);

        let mut headings = vec![(self.names_title.as_str(), Key::Name)];
        let details = network.columns.iter().enumerate();
        headings.extend(details.map(|(i, c)| (c.name.as_str(), Key::Detail(i))));
        // These aren't in the data: they count what boxes made.
        if network.graph.links().is_empty() {
        } else if self.is_two_way {
            headings.push(("links", Key::Links));
        } else {
            headings.extend([("links in", Key::LinksIn), ("links out", Key::LinksOut)]);
        }

        let (mut clicked_heading, mut clicked) = (None, None);
        // The table scrolls down by itself, and this scrolls it sideways.
        let sideways = egui::ScrollArea::horizontal().auto_shrink(false);
        sideways.show(ui, |ui| {
            let mut table = TableBuilder::new(ui)
                // What's in a cell goes side by side.
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .sense(egui::Sense::click())
                .auto_shrink(false)
                // By default it's never less than 200 high, and then the panel around
                // it springs back after being made smaller.
                .min_scrolled_height(0.0)
                .column(Column::initial(260.0).clip(true).resizable(true))
                .columns(
                    Column::initial(130.0).clip(true).resizable(true),
                    headings.len() - 1,
                );
            if let Some(row) = self.scroll_to.take() {
                table = table.scroll_to_row(row, None);
            }
            table
                .header(20.0, |mut header| {
                    for &(text, key) in &headings {
                        header.col(|ui| {
                            let arrow = match (self.sort == key, self.descending) {
                                (false, _) => "",
                                (true, true) => " ▼",
                                (true, false) => " ▲",
                            };
                            let about = match key {
                                Key::Detail(i) => about.get(i),
                                _ => None,
                            };
                            let is_counted =
                                matches!(key, Key::Links | Key::LinksIn | Key::LinksOut);
                            let maker = about.and_then(|a| a.maker);
                            // What isn't in the data is in a weaker colour.
                            let is_made = is_counted || maker.is_some();
                            let text = egui::RichText::new(format!("{text}{arrow}"));
                            let text = if is_made { text.weak() } else { text.strong() };
                            let label = egui::Label::new(text)
                                .selectable(false)
                                .sense(egui::Sense::click());
                            let mut label = ui.add(label);
                            if let Some(about) = about {
                                label = label.on_hover_text(&about.text);
                            }
                            if is_counted {
                                let about = "Counts the links that boxes in the node graph make";
                                label = label.on_hover_text(about);
                            }
                            if let Some(maker) = maker {
                                let maker = egui::RichText::new(maker).small().weak();
                                ui.add(egui::Label::new(maker).selectable(false).truncate());
                            }
                            if label.clicked() {
                                clicked_heading = Some(key);
                            }
                        });
                    }
                })
                .body(|body| {
                    // Only the rows in view are made, so 100,000 are no problem.
                    body.rows(18.0, self.rows.len(), |mut row| {
                        let node = self.rows[row.index()];
                        let is_selected = selected.binary_search(&node).is_ok();
                        row.set_selected(is_selected);
                        let [r, g, b] = colour_of(node);
                        for &(_, key) in &headings {
                            row.col(|ui| {
                                if !is_selected {
                                    // Up to the next cell, so the row is in one piece.
                                    let cell = ui.max_rect();
                                    let cell = cell.expand2(ui.spacing().item_spacing / 2.0);
                                    let tint = egui::Color32::from_rgba_unmultiplied(r, g, b, TINT);
                                    ui.painter().rect_filled(cell, 0.0, tint);
                                }
                                if key == Key::Name {
                                    let colour = egui::Color32::from_rgb(r, g, b);
                                    ui.label(egui::RichText::new("●").color(colour));
                                }
                                let text = cell(network, key, node);
                                // Not selectable, so clicks reach the row.
                                ui.add(egui::Label::new(text).selectable(false).truncate());
                            });
                        }
                        if row.response().clicked() {
                            clicked = Some(node);
                        }
                    });
                });
        });
        if let Some(node) = clicked {
            let keys = ui.input(|i| i.modifiers);
            if keys.shift {
                events.select = Some(self.range_to(node, selected));
            } else {
                self.last = Some(node);
                match keys.command {
                    true => events.toggle = Some(node),
                    false => events.go_to = Some(node),
                }
            }
        }
        if let Some(key) = clicked_heading {
            self.sort_by(key);
            self.update(network);
        }
        events
    }
}

/// The text in one cell.
fn cell(network: &Network, key: Key, node: u32) -> String {
    match key {
        Key::Name => network.names[node as usize].clone(),
        Key::LinksOut => network.graph.outgoing(node).len().to_string(),
        Key::LinksIn => network.graph.incoming(node).len().to_string(),
        Key::Links => network.degree(node).to_string(),
        Key::Detail(c) => network.columns[c].values.show(node),
    }
}

/// Which of two nodes comes first.
fn compare(network: &Network, key: Key, a: u32, b: u32) -> Ordering {
    let graph = &network.graph;
    match key {
        Key::Name => compare_text(&network.names[a as usize], &network.names[b as usize]),
        Key::LinksOut => graph.outgoing(a).len().cmp(&graph.outgoing(b).len()),
        Key::LinksIn => graph.incoming(a).len().cmp(&graph.incoming(b).len()),
        Key::Links => network.degree(a).cmp(&network.degree(b)),
        Key::Detail(c) => match &network.columns[c].values {
            Values::Text(v) => compare_text(&v[a as usize], &v[b as usize]),
            // Rust: `None` counts as less than any `Some`.
            Values::Time(v) => v[a as usize].cmp(&v[b as usize]),
            Values::Number(v) => match (v[a as usize], v[b as usize]) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                // Unknown counts as smallest.
                (a, b) => a.is_some().cmp(&b.is_some()),
            },
        },
    }
}

/// Alphabetical, except that whole numbers go by value: 9 before 10. They come
/// before words, so that every pair of texts is ordered consistently.
fn compare_text(a: &str, b: &str) -> Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(x), Ok(y)) => x.cmp(&y).then(a.cmp(b)),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    use da_core::Graph;

    use super::*;

    fn network() -> Network {
        let numbers = Values::Number(vec![Some(2.0), None, Some(-1.0), Some(10.0)]);
        let words = ["Local", "git", "git", ""].map(String::from).to_vec();
        Network::new(
            Graph::new(4, vec![[0, 1], [2, 1], [3, 0]]).unwrap(),
            ["10", "9", "Serde", "apple"].map(String::from).to_vec(),
            vec![1.0; 3],
            vec![
                da_core::Column {
                    name: "size".into(),
                    values: numbers,
                },
                da_core::Column {
                    name: "source".into(),
                    values: Values::Text(words.into()),
                },
            ],
        )
        .unwrap()
    }

    #[test]
    fn starts_with_the_busiest() {
        assert_eq!(Table::new(&network(), false).rows(), [1, 0, 2, 3]);
    }

    #[test]
    fn keeps_the_search_when_links_change() {
        let mut network = network();
        let mut table = Table::new(&network, false);
        table.search = "git".into();
        table.update(&network);
        assert_eq!(table.rows(), [1, 2]);
        network.graph = Graph::new(4, vec![[2, 0], [2, 3]]).unwrap();
        table.links_changed(&network, true);
        assert_eq!((table.rows(), table.sort), (&[2, 1][..], Key::Links));
        table.links_changed(&network, false);
        assert_eq!(table.sort, Key::LinksIn);
    }

    #[test]
    fn ranges_follow_the_order_of_the_rows() {
        let network = network();
        let mut table = Table::new(&network, false);
        assert_eq!(table.rows(), [1, 0, 2, 3]);
        assert_eq!(table.range_to(2, &[]), [2], "nothing to begin at");
        assert_eq!(table.range_to(2, &[1]), [1, 0, 2]);
        table.last = Some(3);
        assert_eq!(table.range_to(0, &[1]), [0, 2, 3], "upwards too");
        table.search = "git".into();
        table.update(&network);
        assert_eq!(table.range_to(2, &[]), [2], "3 isn't listed now");
    }

    #[test]
    fn can_show_only_some() {
        let network = network();
        let mut table = Table::new(&network, false);
        table.passes = vec![false, true, true, false];
        table.update(&network);
        assert_eq!(table.rows(), [1, 2]);
        assert!(table.is_searching() && !table.finds(0));
        table.search = "serde".into();
        table.update(&network);
        assert_eq!(table.rows(), [2]);
        table.passes = vec![true, false, true, false];
        table.search.clear();
        table.update(&network);
        assert_eq!(table.rows(), [0, 2]);
        table.passes.clear();
        table.update(&network);
        assert_eq!(table.rows().len(), 4);
    }

    #[test]
    fn searches_names_and_details() {
        let network = network();
        let mut table = Table::new(&network, false);
        assert!(!table.is_searching() && table.finds(3));
        for (search, expected) in [("SERDE", vec![2]), (" git ", vec![1, 2]), ("zzz", vec![])] {
            table.search = search.into();
            table.update(&network);
            assert_eq!(table.rows(), expected, "{search}");
            assert!(table.is_searching() && !table.finds(3));
        }
    }

    #[test]
    fn sorts_every_kind_of_column() {
        let network = network();
        let mut table = Table::new(&network, false);
        for (key, expected) in [
            (Key::Name, [1, 0, 2, 3]),
            (Key::Detail(0), [1, 2, 0, 3]),
            (Key::Detail(1), [3, 0, 1, 2]),
            (Key::LinksOut, [0, 2, 3, 1]),
        ] {
            table.sort_by(key);
            table.update(&network);
            assert_eq!(table.rows(), expected, "{key:?}");
        }
        table.sort_by(Key::LinksOut);
        table.update(&network);
        assert_eq!(table.rows(), [1, 0, 2, 3], "clicking again reverses");
    }
}
