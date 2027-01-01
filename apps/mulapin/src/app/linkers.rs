//! Tools that make links, each in its own way, and showing the links they make.

use da_analysis::alike::{Field, MILE, Source, Unit};
use da_analysis::linking::{Detail, Linker, Making, PointsTo, Same, can_point};
use da_core::language;
use da_core::order::alphabetical;
use eframe::egui;

use super::looks::Controls;
use super::words::{count_of, with_commas};
use super::{App, details, styles};
use crate::dataset::{Along, Arrangement, Dataset};
use crate::jobs::{Job, on_spare_cores};
use crate::links::{GAPS, Made};
use crate::repository::FileInfo;

/// The links that tools ask for.
#[derive(Default)]
pub(super) struct Linking {
    /// What they ask for now. `None` until that's known.
    pub wanted: Option<Vec<Making>>,
    /// The version control systems whose history they ask for.
    pub histories: Option<Vec<String>>,
    /// Making them.
    job: Option<Job<Made>>,
}

impl Linking {
    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }
}

/// What a tool that makes links is called.
pub(super) fn title(linker: &Linker) -> &'static str {
    match linker {
        Linker::File => "Links from File",
        Linker::PointsTo(_) => "Link by ID or Name",
        Linker::Same(_) => "Link by Similarity",
        Linker::Imports => "Imports",
        Linker::Code(name) => {
            let known = language::NAMES.iter().find(|known| *known == name);
            known.copied().unwrap_or("Imports")
        }
        Linker::Together => "Changed Together",
    }
}

/// Every kind there is, and what it does.
pub(super) fn all() -> [(Linker, &'static str); 5] {
    [
        (Linker::File, "Show the links that the file has"),
        (
            Linker::PointsTo(PointsTo::default()),
            "Link rows by a detail that says which other row they belong to, like parent_id",
        ),
        (
            Linker::Same(Same::default()),
            "Link nodes that have details in common, or nearly",
        ),
        (
            Linker::Imports,
            "Link each file to the files it imports, includes or uses, in every language",
        ),
        (
            Linker::Together,
            "Link files that the same commits keep changing. That can be chance: it doesn't \
             show that one affects the other.",
        ),
    ]
}

/// Its name and what it goes by.
pub(super) fn describe(linker: &Linker) -> String {
    let title = title(linker);
    let by = match linker {
        Linker::PointsTo(points) => points.from.clone(),
        Linker::Same(same) => {
            let words: Vec<String> = same.details.iter().map(in_words).collect();
            words.join(if same.all { " and " } else { " or " })
        }
        _ => String::new(),
    };
    match by.as_str() {
        "" => title.into(),
        by => format!("{title}: {by}"),
    }
}

/// What the links that are there were made from, such as `int1 → id`, for each tool.
pub(super) fn sources(d: &Dataset) -> Vec<String> {
    let used = d.parts.iter().filter(|part| !part.links.is_empty());
    used.map(|part| source(&part.making.linker, &d.names_are))
        .collect()
}

/// What one kind makes links from. `names_are` is the column with the names.
fn source(linker: &Linker, names_are: &str) -> String {
    match linker {
        Linker::File => "links in the file".into(),
        Linker::PointsTo(points) => {
            let to = match points.to.as_str() {
                "" => names_are,
                to => to,
            };
            format!("{} → {to}", points.from)
        }
        Linker::Same(same) => {
            let words: Vec<String> = same.details.iter().map(in_words).collect();
            words.join(if same.all { " and " } else { " or " })
        }
        Linker::Imports => "imports".into(),
        Linker::Code(language) => format!("{language} imports"),
        Linker::Together => "commits".into(),
    }
}

/// A detail and how near is near enough.
fn in_words(detail: &Detail) -> String {
    let name = detail.column.as_deref().unwrap_or("place");
    match detail.within {
        0.0 => name.into(),
        within if detail.column.is_none() => format!("{name} within {:.1} miles", within / MILE),
        within => match GAPS.iter().find(|g| g.0 == within) {
            // For other numbers that's no more than a guess, so only for the longer ones.
            Some((_, gap)) if within >= 3_600.0 => format!("{name} within {gap}"),
            _ => format!("{name} within {within}"),
        },
    }
}

/// Whether a kind makes sense for what's open, or why not.
fn suits(linker: &Linker, d: &Dataset) -> Result<(), &'static str> {
    let (can, or) = match linker {
        Linker::File => (d.files.is_none(), "Files are linked by other tools"),
        Linker::Imports => (d.files.is_some(), "Only for a repository or folder"),
        Linker::Code(name) => {
            let is_there = |f: &FileInfo| f.languages.iter().any(|known| known == name);
            let is_there = d.files.as_ref().is_some_and(is_there);
            (is_there, "There are no files in this language")
        }
        Linker::Together => {
            let files = d.files.as_ref();
            let has_commits = files.is_some_and(|f| !f.repository.commits.is_empty());
            (has_commits, "It needs a history from a tool like Git")
        }
        Linker::PointsTo(_) | Linker::Same(_) => {
            (d.versions.is_none(), "Not in a network with versions")
        }
    };
    can.then_some(()).ok_or(or)
}

/// What a field is called: its column, or `None` for the place on Earth.
fn name_of(d: &Dataset, field: &Field) -> Option<String> {
    match field.source {
        Source::Column(column) => Some(d.network.columns[column].name.clone()),
        Source::Place { .. } => None,
    }
}

/// The details that nodes can be linked by. What analyses found isn't among them, because
/// that depends on links.
fn choices(d: &Dataset) -> Vec<(Option<String>, Field)> {
    let all = d.fields.iter().map(|f| (name_of(d, f), *f));
    let is_from_analysis =
        |name: &Option<String>| name.as_ref().is_some_and(|n| d.maker(n).is_some());
    let mut all: Vec<_> = all.filter(|(name, _)| !is_from_analysis(name)).collect();
    let title = |name: &Option<String>| name.clone().unwrap_or("place".into());
    all.sort_by(|(a, _), (b, _)| alphabetical(&title(a), &title(b)));
    all
}

impl Controls<'_> {
    /// How links are made, and how many came of it.
    pub fn linker(&mut self, ui: &mut egui::Ui, linker: &mut Linker) {
        let d = self.dataset;
        if let Err(why) = suits(linker, d) {
            ui.weak(why);
            return;
        }
        match linker {
            Linker::PointsTo(points) => points_to(ui, d, points),
            Linker::Same(same) => same_detail(ui, d, same),
            Linker::File | Linker::Imports | Linker::Code(_) | Linker::Together => {}
        }
        // Until they're made, there's nothing to say about them.
        let Some(part) = d.parts.iter().find(|p| p.making.linker == *linker) else {
            if self.linking {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("Making links");
                });
            }
            return;
        };
        if let Some(problem) = &part.problem {
            ui.colored_label(ui.visuals().warn_fg_color, problem);
            return;
        }
        ui.label(count_of(part.links.len(), "link"));
        if part.skipped > 0 && d.files.is_some() {
            // How many there are changes from version to version.
            ui.weak("The rest are from other tools");
        } else if part.skipped > 0 {
            let more = with_commas(part.skipped as u64);
            ui.weak(format!("{more} more linked by other tools"));
        }
        if part.lost > 0 {
            let lost = count_of(part.lost, "row");
            ui.weak(format!("{lost} without a match"));
        }
    }
}

/// Choosing which column points, and to what.
fn points_to(ui: &mut egui::Ui, d: &Dataset, points: &mut PointsTo) {
    let columns = &d.network.columns;
    let widest = details::widest(columns);
    let choose = |ui: &mut egui::Ui, label: &str, now: &mut String, or: &str, is_to: bool| {
        ui.horizontal(|ui| {
            ui.label(label);
            let shown = if now.is_empty() { or } else { now.as_str() }.to_string();
            egui::ComboBox::from_id_salt(label)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (_, column) in d.listed() {
                        // Going by what nodes are called works in any data.
                        if is_to && column.name == d.names_are {
                            let example = d.network.names.first().cloned();
                            if details::line(ui, now.is_empty(), or, example, widest) {
                                now.clear();
                            }
                            continue;
                        }
                        if !can_point(&column.values) {
                            continue;
                        }
                        // Links can't depend on what analyses found, which depends on links.
                        if d.maker(&column.name).is_some() {
                            continue;
                        }
                        let is_it = *now == column.name;
                        let example = column.values.example();
                        if details::line(ui, is_it, &column.name, example, widest) {
                            now.clone_from(&column.name);
                        }
                    }
                });
        });
    };
    choose(ui, "Each", &mut points.from, "choose a column", false);
    choose(ui, "is the", &mut points.to, &d.names_are, true);
    ui.weak("of the row it belongs to");
}

/// Choosing what linked nodes have in common.
fn same_detail(ui: &mut egui::Ui, d: &Dataset, same: &mut Same) {
    let choices = choices(d);
    let mut removed = None;
    for (i, detail) in same.details.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(detail.column.as_deref().unwrap_or("place"));
            if let Some((_, field)) = choices.iter().find(|(name, _)| *name == detail.column) {
                nearness(ui, i, field.unit, &mut detail.within);
            }
            if ui
                .small_button("×")
                .on_hover_text("Don't go by this")
                .clicked()
            {
                removed = Some(i);
            }
        });
    }
    if let Some(i) = removed {
        same.details.remove(i);
    }
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("add detail")
            .selected_text("add a detail")
            .show_ui(ui, |ui| {
                let columns = &d.network.columns;
                let widest = details::widest(columns);
                for (column, field) in &choices {
                    if same.details.iter().any(|d| d.column == *column) {
                        continue;
                    }
                    let example = match field.source {
                        Source::Column(column) => columns[column].values.example(),
                        Source::Place { .. } => None,
                    };
                    let name = column.as_deref().unwrap_or("place");
                    if details::line(ui, false, name, example, widest) {
                        same.details.push(Detail {
                            column: column.clone(),
                            within: field.within,
                        });
                    }
                }
            });
        if same.details.len() > 1 {
            ui.selectable_value(&mut same.all, false, "any")
                .on_hover_text("Nodes that match on anything here");
            ui.selectable_value(&mut same.all, true, "all")
                .on_hover_text("Only nodes that match on everything here");
        }
    });
}

/// How far apart values may be and still match. `i` tells apart several of these.
pub(super) fn nearness(ui: &mut egui::Ui, i: usize, unit: Unit, within: &mut f64) {
    let limits = 0.0..=f64::MAX;
    match unit {
        Unit::Words => {}
        Unit::Number => {
            ui.label("within");
            let speed = (*within / 50.0).max(0.01);
            ui.add(egui::DragValue::new(within).range(limits).speed(speed));
        }
        Unit::Kilometers => {
            ui.label("within");
            // Shown in miles, and kept in kilometers.
            let mut miles = *within / MILE;
            let value = egui::DragValue::new(&mut miles).max_decimals(1);
            let value = value.range(0.0..=12_500.0).speed(1.0).suffix(" miles");
            if ui.add(value).changed() {
                *within = miles * MILE;
            }
        }
        Unit::Seconds => {
            ui.label("within");
            let known = GAPS.iter().find(|g| g.0 == *within);
            let name = known.map_or(format!("{within} seconds"), |g| g.1.into());
            egui::ComboBox::from_id_salt(("within", i))
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (gap, name) in GAPS {
                        ui.selectable_value(within, gap, name);
                    }
                });
        }
    }
}

impl App {
    /// Whether tools ask for other links than those that are shown.
    pub(super) fn needs_links(&self) -> bool {
        let wanted = self.linking.wanted.as_ref();
        let d = self.dataset.as_ref();
        wanted
            .zip(d)
            .is_some_and(|(wanted, d)| !d.is_linked_by(wanted))
    }

    /// Start making links if tools ask for others.
    pub(super) fn refresh_links(&mut self, ctx: &egui::Context) {
        // Every step of dragging a number would start again.
        let can = !self.busy() && !self.linking.is_busy() && !ctx.egui_is_using_pointer();
        if !can || !self.needs_links() {
            return;
        }
        let (Some(d), Some(makings)) = (&self.dataset, &self.linking.wanted) else {
            return;
        };
        // What's being looked for is about the links there were.
        self.finding.stop();
        let wanted = d.want_links(makings.clone());
        self.linking.job = Some(Job::start(ctx, move || {
            Ok(on_spare_cores(|| wanted.make()))
        }));
    }

    /// Show the links once they're made.
    pub(super) fn receive_links(&mut self, ctx: &egui::Context) {
        let Some(result) = self.linking.job.as_ref().and_then(Job::poll) else {
            return;
        };
        self.linking.job = None;
        let Some(d) = &mut self.dataset else { return };
        let hid_some = d.hides_unlinked();
        match result {
            Err(e) => {
                self.error = Some(e);
                // It would only fail again.
                self.linking.wanted = None;
            }
            // Made for something else that was shown before, so it starts again.
            Ok(made) => {
                if d.take_links(made) == Some(true) {
                    self.links_changed(ctx, hid_some);
                }
            }
        }
    }

    /// Show the same nodes with the links they have now.
    fn links_changed(&mut self, ctx: &egui::Context, hid_some: bool) {
        self.layout = None;
        self.finding.stop();
        let (Some(d), Some(table)) = (&mut self.dataset, &mut self.table) else {
            return;
        };
        table.links_changed(&d.network, !d.has_direction());
        let time = self.timeline.as_ref();
        let styles = styles(d, &self.paint, table, time, &self.several.nodes);
        let shown =
            self.renderer
                .set_network(&self.gpu.device, &d.positions, &styles, &d.links_to_draw());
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
        // They came from the links there were.
        self.link_places = None;

        // Nodes placed by their links need new places, and so do those that were
        // hidden for having none. Others stay put.
        let hides_some = hid_some || d.hides_unlinked();
        let has_links = !d.network_for_places().graph.links().is_empty();
        let by_links = |a: &Along| *a == Along::Links;
        match d.arrangement {
            Arrangement::Links | Arrangement::Scattered if has_links => {
                self.arrange_by_links(ctx);
            }
            Arrangement::Links => self.scatter(),
            Arrangement::Orbits if !d.has_orbits() => self.scatter(),
            Arrangement::Orbits => self.arrange_on_orbits(),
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
        self.update_tools();
        self.gather_again();
        self.connect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_say_what_they_come_from() {
        let to = |to: &str| {
            let (from, to) = ("int1".into(), to.into());
            source(&Linker::PointsTo(PointsTo { from, to }), "name")
        };
        assert_eq!(
            (to("id").as_str(), to("").as_str()),
            ("int1 → id", "int1 → name")
        );
        let detail = |column: &str| Detail {
            column: Some(column.into()),
            within: 0.0,
        };
        let details = vec![detail("kind"), detail("owner")];
        let same = |all| {
            let details = details.clone();
            source(&Linker::Same(Same { details, all }), "name")
        };
        assert_eq!(
            (same(true).as_str(), same(false).as_str()),
            ("kind and owner", "kind or owner")
        );
        assert_eq!(source(&Linker::Code("Rust".into()), "name"), "Rust imports");
    }
}
