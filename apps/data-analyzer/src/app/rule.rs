//! Turning what's ticked into links between all nodes. The links are worked out
//! in the background and only added once their number has been seen.

use std::collections::HashSet;

use da_analysis::alike::{Field, Unit};
use da_analysis::filter::Analysis;
use da_analysis::rule::{Linked, MOST_LINKS, TooMany, link_everyone};
use da_core::Network;
use eframe::egui;

use super::analyses::Nodes;
use super::{App, styles};
use crate::dataset::{Along, Arrangement, Looks, RuleLinks};
use crate::jobs::Job;

/// A network with links from a rule, ready to be shown.
pub(super) struct Proposal {
    linked: Linked,
    looks: Looks,
    /// What made the links. `None` when they're being removed.
    rule: Option<RuleLinks>,
}

/// The rule being worked out, and what came of it.
#[derive(Default)]
pub(super) struct Rule {
    job: Option<Job<Proposal>>,
    /// The answer, until it's used or something else is ticked.
    answer: Option<Result<Box<Proposal>, String>>,
}

impl Rule {
    /// Whether it's still being worked out.
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }
}

/// Work out the links. Slow, so not for the UI thread.
fn propose(
    network: &Network,
    keep: usize,
    fields: &[Field],
    all: bool,
    text: String,
    within: Nodes,
) -> Result<Proposal, String> {
    let mut linked = match within {
        None => link_everyone(network, keep, fields, all),
        Some(nodes) => {
            // Nodes without details match nobody.
            let mut part = network.clone();
            part.columns.iter_mut().for_each(|c| c.values.keep(&nodes));
            link_everyone(&part, keep, fields, all)
        }
    }
    .map_err(refusal)?;
    linked.network.columns.clone_from(&network.columns);
    let rule = (!fields.is_empty()).then_some(RuleLinks { from: keep, text });
    Ok(Proposal {
        looks: Looks::new(&linked.network),
        linked,
        rule,
    })
}

/// Why there are no links, and what to do about it.
fn refusal(why: TooMany) -> String {
    let most = with_commas(MOST_LINKS as u64);
    let why = match why {
        TooMany::Links(count) => {
            let count = with_commas(count);
            format!("That would make {count} links. The most is {most}.")
        }
        TooMany::MoreLinks => format!("That would make more than {most} links, which is the most."),
        TooMany::Checks => "That leaves too many pairs of nodes to compare.".into(),
    };
    format!("{why} Tick something rarer, set a smaller distance, or match on all.")
}

/// 1234567 as "1,234,567".
pub(super) fn with_commas(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// "1 link", "2 links".
pub(super) fn count_of(number: usize, what: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{} {what}{plural}", with_commas(number as u64))
}

impl App {
    /// Forget an answer that no longer fits what's ticked.
    pub(super) fn forget_rule(&mut self) {
        self.rule = Rule::default();
    }

    /// Start working out the links for what's ticked, or without the rule's.
    pub(super) fn start_rule(&mut self, ctx: &egui::Context, is_removal: bool) {
        let Some(d) = &self.dataset else { return };
        let network = d.network.clone();
        let keep = d.rule.as_ref().map_or(d.draw_links.len(), |r| r.from);
        let (fields, all, text) = match is_removal {
            true => (Vec::new(), false, String::new()),
            false => self.matching.rule(),
        };
        // Only those wired into the box, if there is one.
        let within = self.analyses.wired.get(&Analysis::Connect);
        let within = within.cloned().flatten();
        self.rule.answer = None;
        self.rule.job = Some(Job::start(ctx, move || {
            propose(&network, keep, &fields, all, text, within)
        }));
    }

    /// Take in what has been worked out.
    pub(super) fn receive_rule(&mut self, ctx: &egui::Context) {
        let Some(result) = self.rule.job.as_ref().and_then(Job::poll) else {
            return;
        };
        self.rule.job = None;
        match result {
            // Removing was asked for outright, so there's nothing to confirm.
            Ok(p) if p.rule.is_none() => self.relink(ctx, p),
            result => self.rule.answer = Some(result.map(Box::new)),
        }
    }

    /// The button to connect everyone, and what it would do.
    pub(super) fn rule_section(&mut self, ui: &mut egui::Ui) {
        if self.dataset.as_ref().is_some_and(|d| d.versions.is_some()) {
            ui.weak("Links of your own can't be made in a network with versions.");
            return;
        }
        let ctx = ui.ctx().clone();
        let has_rule = self.dataset.as_ref().is_some_and(|d| d.rule.is_some());
        if self.rule.is_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Counting links");
            });
            return;
        }
        let mut make = false;
        let mut cancel = false;
        match &self.rule.answer {
            None => {
                let part = self.analyses.wired.get(&Analysis::Connect);
                let title = match part.and_then(Option::as_ref) {
                    None => "Apply to everyone…".into(),
                    Some(nodes) => {
                        let count = nodes.iter().filter(|n| **n).count() as u64;
                        format!("Apply to the {} wired in…", with_commas(count))
                    }
                };
                let hint = "Turns what's ticked into links between all nodes that match, \
                            not only this one. Shows how many first.";
                let can = !self.busy() && !self.matching.rule().0.is_empty();
                let button = ui.add_enabled(can, egui::Button::new(title));
                let button = button.on_hover_text(hint);
                if button.clicked() {
                    self.start_rule(&ctx, false);
                }
            }
            Some(Err(why)) => {
                ui.colored_label(ui.visuals().warn_fg_color, why);
                cancel = ui.button("OK").clicked();
            }
            Some(Ok(p)) => {
                let skipped = match p.linked.skipped {
                    0 => String::new(),
                    n => format!(" {} are linked already.", count_of(n, "more pair")),
                };
                if p.linked.made == 0 {
                    ui.label(format!("No new links to make.{skipped}"));
                    cancel = ui.button("OK").clicked();
                } else {
                    let links = count_of(p.linked.made, "link");
                    let nodes = count_of(p.linked.nodes, "node");
                    ui.label(format!("{links} between {nodes}.{skipped}"));
                    if has_rule {
                        ui.weak("They replace the links from the last rule.");
                    }
                    ui.horizontal(|ui| {
                        let button = egui::Button::new("Make links");
                        make = ui.add_enabled(!self.busy(), button).clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                }
            }
        }
        if cancel {
            self.rule.answer = None;
        }
        if make && let Some(Ok(proposal)) = self.rule.answer.take() {
            self.relink(&ctx, *proposal);
        }
    }

    /// What made the links, with a button to remove them again.
    pub(super) fn made_links(&mut self, ui: &mut egui::Ui) {
        let Some(d) = &self.dataset else { return };
        let Some(rule) = &d.rule else { return };
        let made = count_of(d.draw_links.len() - rule.from, "link");
        ui.weak(format!("{made} from your rule: {}", rule.text));
        let can_remove = !self.busy() && !self.rule.is_busy();
        let button = egui::Button::new("Remove these links");
        if ui.add_enabled(can_remove, button).clicked() {
            self.start_rule(&ui.ctx().clone(), true);
        }
    }

    /// Show the same nodes with other links.
    fn relink(&mut self, ctx: &egui::Context, proposal: Proposal) {
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        // Its places came from the old links, and so would any communities.
        self.layout = None;
        self.finding.stop();
        let hid_some = d.hides_unlinked();
        d.relink(proposal.linked.network, proposal.looks, proposal.rule);
        table.links_changed(&d.network, d.rule.is_some() || !d.has_direction());
        let time = self.timeline.as_ref();
        let styles = styles(d, &self.colouring, table, time, &self.several.nodes);
        let shown =
            self.renderer
                .set_network(&self.gpu.device, &d.positions, &styles, &d.draw_links);
        if let Err(e) = shown {
            self.error = Some(e);
        }
        self.settings.link_opacity = d.link_opacity();
        self.detail.forget_limit();
        self.moving = None;
        self.hovered = None;
        self.sight.forget();
        self.picked_at = None;
        self.stale = true;

        // Nodes placed by their links need new places, and so do those that were
        // hidden for having none. Others stay put.
        let hides_some = hid_some || d.hides_unlinked();
        let has_links = !d.draw_links.is_empty();
        let by_links = |a: &Along| *a == Along::Links;
        match d.arrangement {
            Arrangement::Links | Arrangement::Scattered if has_links => {
                self.arrange_by_links(ctx);
                self.fit();
            }
            Arrangement::Links => self.scatter(),
            Arrangement::Globe if hides_some => self.arrange_on_globe(),
            Arrangement::Axes if hides_some || d.along.iter().any(by_links) => {
                let along = d.along.map(|a| match a {
                    Along::Links if !has_links => Along::Flat,
                    a => a,
                });
                self.arrange_on_axes(ctx, along);
            }
            _ => {}
        }
        self.gather_again();
        self.connect();
    }
}

/// Which of a node's links lead to nodes that already have a line to them.
pub(super) fn is_drawn(drawn: &HashSet<u32>, node: u32, [a, b]: [u32; 2]) -> bool {
    drawn.contains(if a == node { &b } else { &a })
}

/// A detail and how near is near enough, in words.
pub(super) fn describe(title: &str, field: &Field, gaps: &[(f64, &str)]) -> String {
    let within = field.within;
    match field.unit {
        Unit::Words => title.into(),
        _ if within == 0.0 => title.into(),
        Unit::Number => format!("{title} within {within}"),
        Unit::Kilometres => format!("{title} within {within} km"),
        Unit::Seconds => match gaps.iter().find(|g| g.0 == within) {
            Some((_, name)) => format!("{title} within {name}"),
            None => format!("{title} within {within} seconds"),
        },
    }
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Graph, Values};

    use super::*;

    #[test]
    fn numbers_are_readable() {
        let shown = [0, 999, 1_000, 65_113, 2_120_000_000].map(with_commas);
        assert_eq!(shown, ["0", "999", "1,000", "65,113", "2,120,000,000"]);
        assert_eq!(count_of(1, "link"), "1 link");
        assert_eq!(count_of(2_000, "node"), "2,000 nodes");
    }

    #[test]
    fn links_only_nodes_that_are_wired_in() {
        let kinds = Values::Text(["x", "x", "y", "x"].map(String::from).to_vec());
        let network = Network {
            graph: Graph::new(4, vec![[2, 3]]).unwrap(),
            names: ["a", "b", "c", "d"].map(String::from).to_vec(),
            strength: vec![1.0],
            columns: vec![Column {
                name: "kind".into(),
                values: kinds,
            }],
        };
        let summaries = [network.columns[0].values.summary()];
        let fields = da_analysis::alike::fields(&network, &summaries);
        let made = |within| propose(&network, 1, &fields, false, String::new(), within).unwrap();
        assert_eq!(made(None).linked.made, 3);
        let some = made(Some(vec![true, false, true, true])).linked;
        assert_eq!(some.network.graph.links(), [[2, 3], [0, 3]]);
        // The rest keep their details all the same.
        assert_eq!(some.network.columns, network.columns);
    }

    #[test]
    fn refusals_say_what_to_do() {
        let text = refusal(TooMany::Links(2_000_000));
        assert!(text.contains("2,000,000 links") && text.contains("1,000,000."));
        assert!(refusal(TooMany::Checks).contains("Tick something rarer"));
    }
}
