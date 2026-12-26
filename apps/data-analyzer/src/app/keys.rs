//! Finding key nodes, and the lists of what was found.

use da_analysis::filter::Analysis;
use da_analysis::keys::Search;
use eframe::egui;

use super::analyses::Nodes;
use super::finding::{Kind, Task, What};
use super::rule::with_commas;
use super::{App, panel};
use crate::key_nodes::{KeyNodes, Measure};

/// Most connections listed.
const MAX_BRIDGES: usize = 50;

/// Which list is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum List {
    Nodes(Measure),
    Bridges,
}

impl List {
    const ALL: [Self; 4] = [
        Self::Nodes(Measure::Paths),
        Self::Nodes(Measure::Influence),
        Self::Nodes(Measure::CutsOff),
        Self::Bridges,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Nodes(Measure::Paths) => "Paths",
            Self::Nodes(Measure::Influence) => "Influence",
            Self::Nodes(Measure::CutsOff) => "Cuts off",
            Self::Bridges => "Links",
        }
    }

    /// What the numbers mean.
    fn about(self) -> &'static str {
        match self {
            Self::Nodes(Measure::Paths) => "How many of all shortest paths go through each node.",
            Self::Nodes(Measure::Influence) => {
                "The share each node has: more if influential nodes link to it."
            }
            Self::Nodes(Measure::CutsOff) => "How many nodes would be cut off without each node.",
            Self::Bridges => "How many nodes would be cut off without each connection.",
        }
    }
}

impl App {
    /// Start looking for key nodes among some nodes.
    pub(super) fn find_key_nodes(&mut self, ctx: &egui::Context, within: Nodes, by_itself: bool) {
        let Some(d) = &self.dataset else { return };
        // The links a rule made have no direction. Only when there are no others
        // can direction be left out altogether.
        let two_way = !d.has_direction() || d.rule.as_ref().is_some_and(|r| r.from == 0);
        let old = d.keys.clone();
        let search = Search {
            two_way,
            ..Search::default()
        };
        let among = within.clone();
        let task = Task {
            kind: Kind::Tool(Analysis::KeyNodes),
            steps: search.steps(),
            within,
            by_itself,
        };
        self.find(
            ctx,
            task,
            move |network, step| {
                let mut keys = search.run(network, step)?;
                if let Some(nodes) = &among {
                    keys.share_among(nodes);
                }
                Some(keys)
            },
            move |network, keys| What::Keys(KeyNodes::add(network, old.as_ref(), keys, search)),
        );
    }

    /// The lists, and a click to go to a node.
    pub(super) fn keys_found(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let Some(keys) = &d.keys else { return };
        let network = &d.network;
        ui.horizontal(|ui| {
            for list in List::ALL {
                ui.selectable_value(&mut self.key_list, list, list.title());
            }
        });
        let list = self.key_list;
        ui.weak(list.about());
        if list == List::Nodes(Measure::Paths) && !keys.is_exact {
            let starts = with_commas(keys.starts as u64);
            let how = format!(
                "Following paths from every node would take long, so they start from {starts} \
                 picked at random. Seed {}.",
                keys.search.seed
            );
            ui.weak(format!("Estimated from {starts} nodes."))
                .on_hover_text(how);
        }
        // What to show on each line, and where a click goes.
        let name = |n: u32| network.names[n as usize].as_str();
        let lines: Vec<(String, String, u32)> = match list {
            List::Nodes(measure) => {
                let values = &network.columns[keys.column(measure)].values;
                let unit = if measure == Measure::CutsOff { "" } else { "%" };
                let line = |&n: &u32| (name(n).into(), values.show(n) + unit, n);
                keys.top(measure).iter().map(line).collect()
            }
            List::Bridges => {
                let shown = keys.bridges.iter().take(MAX_BRIDGES);
                let line = |b: &da_analysis::keys::Bridge| {
                    // The better connected end first, which is what the other
                    // usually hangs on.
                    let [a, b_end] = b.ends;
                    let (a, z) = if network.degree(b_end) > network.degree(a) {
                        (b_end, a)
                    } else {
                        (a, b_end)
                    };
                    let title = format!("{} – {}", name(a), name(z));
                    (title, with_commas(b.cuts_off as u64), a)
                };
                shown.map(line).collect()
            }
        };
        let mut go_to = None;
        if lines.is_empty() && !keys.outdated {
            ui.label("None: nothing hangs on a single one.");
        }
        // Numbers go first, all as wide as the longest, so they stay in view.
        let width = lines.iter().map(|l| l.1.len()).max().unwrap_or(0);
        panel::tall_list(ui, "key nodes", |ui| {
            for (title, value, node) in &lines {
                ui.horizontal(|ui| {
                    ui.weak(format!("{value:>width$}"));
                    let is_selected = self.selected == Some(*node);
                    if ui
                        .selectable_label(is_selected, panel::line(title, self.stands_out(*node)))
                        .clicked()
                    {
                        go_to = Some(*node);
                    }
                });
            }
            let more = match list {
                List::Bridges => keys.bridges.len().saturating_sub(MAX_BRIDGES),
                List::Nodes(_) => 0,
            };
            if more > 0 {
                ui.weak(format!("and {} more", with_commas(more as u64)));
            }
        });
        if let Some(node) = go_to {
            self.go_to(node);
        }
    }
}
