//! Folders as nodes of their own: selecting one, and what its inspector says.

use da_analysis::layers::Toward;
use da_core::time;
use eframe::egui;

use super::tools::Pick;
use super::words::with_commas;
use super::{App, panel};
use crate::pins::Spot;
use crate::repository::Other;

/// Commits listed for a folder.
const MAX_COMMITS: usize = 200;
/// Lines in each list of links or files.
const MAX_LISTED: usize = 300;

impl App {
    /// The one thing that's selected: a node or a folder. There's none while several nodes
    /// are, which [`Self::chosen_nodes`] has.
    pub(super) fn chosen(&self) -> Option<Spot> {
        let folder = self.container.as_ref().map(|c| Spot::Folder(c.folder));
        self.selected.map(Spot::Node).or(folder)
    }

    /// Select a node or a folder and highlight its links, or clear the selection.
    pub(super) fn choose(&mut self, what: Option<Spot>) {
        let had_several = !self.several.nodes.is_empty();
        if self.chosen() == what && !had_several {
            return;
        }
        self.several = Default::default();
        self.look_later = false;
        self.commits_with = None;
        self.selected = None;
        self.container = None;
        match what {
            Some(Spot::Node(node) | Spot::Link([node, _])) => self.selected = Some(node),
            Some(Spot::Folder(folder)) => self.gather(folder),
            None => {}
        }
        self.scan();
        if had_several {
            // Their rings are part of how nodes look.
            self.recolor();
        }
    }

    /// Select something and look at it.
    pub(super) fn go_to_spot(&mut self, what: Spot) {
        self.choose(Some(what));
        self.show_inspector();
        self.look_at_selection();
        if let (Some(node), Some(table)) = (self.selected, &mut self.table) {
            table.scroll_to(node);
        }
    }

    /// Work out what the selected folder has in it and is linked to.
    fn gather(&mut self, folder: usize) {
        let Some(d) = &self.dataset else { return };
        self.container = d.files.as_ref().map(|files| {
            let links = d.network.graph.links();
            files.container(folder, &d.absent, links)
        });
    }

    /// The same for another version, or with other links.
    pub(super) fn gather_again(&mut self) {
        if let Some(folder) = self.container.as_ref().map(|c| c.folder) {
            self.gather(folder);
        }
        self.count_again();
    }

    /// The most important things about the selected folder, in a few lines.
    pub(super) fn folder_brief(&mut self, ui: &mut egui::Ui) {
        let (Some(d), Some(c)) = (&self.dataset, &self.container) else {
            return;
        };
        let Some(files) = &d.files else { return };
        let count = |n: usize, word: &str| {
            let s = if n == 1 { "" } else { "s" };
            format!("{} {word}{s}", with_commas(n as u64))
        };
        if c.files.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, "It isn't in this version.");
        } else {
            let there = |f: &&usize| files.counts[**f] > 0;
            let folders = files.folders[c.folder].folders.iter().filter(there);
            let (files, folders) = (count(c.files.len(), "file"), folders.count());
            ui.label(match folders {
                0 => files,
                _ => format!("{files}, {} in it", count(folders, "folder")),
            });
            let passing = c.files.iter().filter(|&&f| self.stands_out(f)).count();
            if passing < c.files.len() {
                ui.weak(format!("{} not filtered out", with_commas(passing as u64)));
            }
        }
        let sum = |links: &[(Other, u32)]| links.iter().map(|l| l.1 as usize).sum::<usize>();
        let (to, from) = (sum(&c.to), sum(&c.from));
        if d.has_direction() {
            ui.weak(format!("{} out, {} in", count(to, "link"), from));
        } else {
            ui.weak(format!("{} to others", count(to + from, "link")));
        }
        ui.weak(format!("{} within", count(c.within, "link")));
        if !c.commits.is_empty() {
            ui.weak(format!("{} changed it", count(c.commits.len(), "commit")));
        }
    }

    /// Ways to filter by the selected folder.
    pub(super) fn folder_filters(&mut self, ui: &mut egui::Ui) {
        let (Some(d), Some(c)) = (&self.dataset, &self.container) else {
            return;
        };
        let Some(files) = &d.files else { return };
        let mut picks = Vec::new();
        // The top has everything in it.
        if c.folder > 0 {
            let path = files.folders[c.folder].path.clone();
            let hint = "Fades everything outside this folder";
            picks.push(("Only this", Pick::Folder(path), hint));
            if d.directed_links() > 0 {
                let hint = "Fades everything else. Stays on while you go from one to another.";
                picks.push(("What it needs", Pick::Near(Toward::Needs), hint));
                picks.push(("What needs it", Pick::Near(Toward::NeededBy), hint));
            }
        }
        ui.horizontal_wrapped(|ui| {
            for (word, pick, hint) in picks {
                let is_on = self.tools.is_picked(&pick);
                if ui
                    .selectable_label(is_on, word)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.tools.pick(&pick);
                }
            }
        });
    }

    /// Everything about the selected folder, with links to its neighbors.
    pub(super) fn folder_section(&mut self, ui: &mut egui::Ui) {
        if let Some(c) = &self.container {
            self.pins_on(ui, Spot::Folder(c.folder));
        }
        self.folder_brief(ui);
        let (Some(d), Some(c)) = (&self.dataset, &self.container) else {
            return;
        };
        let Some(files) = &d.files else { return };
        let mut go = None;
        let title = |other: Other| match other {
            Other::Folder(f) => format!("{}/", files.folders[f].path),
            Other::File(f) => d.network.names[f as usize].clone(),
        };
        let spot = |other: Other| match other {
            Other::Folder(f) => Spot::Folder(f),
            Other::File(f) => Spot::Node(f),
        };
        if let Some(parent) = files.folders[c.folder].parent
            && parent > 0
        {
            ui.horizontal(|ui| {
                ui.weak("In");
                if ui.link(title(Other::Folder(parent))).clicked() {
                    go = Some(Spot::Folder(parent));
                }
            });
        }
        let lists = match d.has_direction() {
            true => vec![("Links to", c.to.clone()), ("Linked from", c.from.clone())],
            false => {
                // It's chance which end of such a link comes first.
                let mut both = c.to.clone();
                for &(other, count) in &c.from {
                    match both.iter_mut().find(|l| l.0 == other) {
                        Some(known) => known.1 += count,
                        None => both.push((other, count)),
                    }
                }
                both.sort_by_key(|&(other, count)| (std::cmp::Reverse(count), other));
                vec![("Linked with", both)]
            }
        };
        for (name, links) in lists {
            section(ui, name, links.len(), true, |ui| {
                for &(other, count) in links.iter().take(MAX_LISTED) {
                    ui.horizontal(|ui| {
                        ui.weak(format!("{count:>4}"));
                        if ui.link(title(other)).clicked() {
                            go = Some(spot(other));
                        }
                    });
                }
                more(ui, links.len(), MAX_LISTED);
            });
        }
        let folder = &files.folders[c.folder];
        let folders = folder.folders.iter().filter(|&&f| files.counts[f] > 0);
        let folders: Vec<Other> = folders.map(|&f| Other::Folder(f)).collect();
        let own = folder.files.iter().filter(|&&f| !d.absent[f as usize]);
        let own: Vec<Other> = own.map(|&f| Other::File(f)).collect();
        for (name, inside) in [("Folders in it", folders), ("Files right in it", own)] {
            section(ui, name, inside.len(), false, |ui| {
                for &other in inside.iter().take(MAX_LISTED) {
                    if ui.link(title(other)).clicked() {
                        go = Some(spot(other));
                    }
                }
                more(ui, inside.len(), MAX_LISTED);
            });
        }
        section(ui, "Commits", c.commits.len(), false, |ui| {
            for &commit in c.commits.iter().take(MAX_COMMITS) {
                let commit = &files.repository.commits[commit as usize];
                let date = time::format(commit.time);
                ui.horizontal(|ui| {
                    ui.weak(date.split(' ').next().unwrap_or_default());
                    ui.label(&commit.subject);
                });
            }
            more(ui, c.commits.len(), MAX_COMMITS);
        });
        if let Some(spot) = go {
            self.go_to_spot(spot);
        }
    }
}

/// A list in the inspector that can be folded away. Nothing at all when it's empty.
fn section(
    ui: &mut egui::Ui,
    name: &str,
    count: usize,
    is_open: bool,
    lines: impl FnOnce(&mut egui::Ui),
) {
    if count == 0 {
        return;
    }
    egui::CollapsingHeader::new(format!("{name} ({})", with_commas(count as u64)))
        .id_salt(name)
        .default_open(is_open)
        .show(ui, |ui| panel::list(ui, name, 170.0, lines));
}

/// How many didn't fit on a list.
fn more(ui: &mut egui::Ui, count: usize, shown: usize) {
    if count > shown {
        ui.weak(format!("and {} more", with_commas((count - shown) as u64)));
    }
}
