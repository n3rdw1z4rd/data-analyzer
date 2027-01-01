//! Noticing changes that aren't saved: a reminder at the bottom, and a question before
//! something else is opened. Closing needs no question, since the session is kept.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use da_analysis::filter::{Filter, Step};
use eframe::egui;

use super::App;
use crate::dataset::Source;
use crate::rescue::{self, Aside, Kept, Sessions};

/// Look for changes this often at most.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// What the settings about the node graph begin with, and the graph itself is called.
const GRAPH: &str = "node graph";
/// What a project keeps that's only about where someone is looking, or how they like
/// the app. Nobody would miss it.
const PASSING: [&str; 8] = [
    "camera",
    "selected",
    "selected folder",
    "selected nodes",
    "version",
    "time at",
    "names",
    "frame selection",
];

/// What's kept between starts.
#[derive(Default)]
pub(super) struct Session {
    /// The file that what's open came from, if it's from an earlier session.
    pub ours: Option<Kept>,
    /// The one that's being opened.
    pub opening: Option<PathBuf>,
    /// Unsaved ones that made room for others.
    pub aside: Vec<Aside>,
    /// It's kept already, so there's nothing left to do.
    is_done: bool,
}

/// Knows how things were when they were opened or saved.
#[derive(Default)]
pub(super) struct Unsaved {
    /// As they are in the file.
    saved: BTreeMap<String, String>,
    /// As they are in the file that's being written.
    pub saving: BTreeMap<String, String>,
    /// Something changed since, when that was last looked at.
    pub found: bool,
    looked: Option<Instant>,
    /// What the window is called.
    title: String,
}

/// What to do once unsaved changes are dealt with.
pub(super) enum Leaving {
    /// Show another network.
    Open(Source),
    /// Close the app, though the session couldn't be kept.
    Quit,
}

/// Leave out what isn't worth a question.
fn without_passing(mut view: BTreeMap<String, String>) -> BTreeMap<String, String> {
    // Results are out of date after merely going to another version.
    view.retain(|name, _| !PASSING.contains(&&**name) && !name.ends_with(" outdated"));
    view
}

impl App {
    /// Everything a project would keep that's worth a question before it's lost.
    pub(super) fn worth_keeping(&self) -> BTreeMap<String, String> {
        without_passing(self.view_to_save())
    }

    /// Things are safe the way they are in `view`.
    pub(super) fn count_as_saved(&mut self, view: BTreeMap<String, String>) {
        self.unsaved.saved = view;
        self.unsaved.looked = None;
        if let Some(d) = self.dataset.as_mut().filter(|d| d.rescued) {
            d.rescued = false;
            if let Some(kept) = self.session.ours.take() {
                rescue::discard(&kept);
            }
        }
    }

    /// Another network was opened. What changes from here on is worth a reminder.
    pub(super) fn start_noticing(&mut self) {
        self.unsaved.saved = self.worth_keeping();
        self.unsaved.looked = None;
    }

    /// If all that changed is that a Git tool was added, that's nothing to save.
    pub(super) fn forget_git_tool(&mut self) {
        let now = self.worth_keeping();
        if is_same_without_git(&now, &self.unsaved.saved) {
            self.start_noticing();
        }
    }

    /// Whether anything would be lost.
    fn has_changes(&self) -> bool {
        // A measurement turns things on and off by itself.
        let d = self.dataset.as_ref().filter(|_| self.bench.is_none());
        d.is_some_and(|d| d.rescued || self.worth_keeping() != self.unsaved.saved)
    }

    /// Keep the reminder and the window's title up to date.
    pub(super) fn notice_changes(&mut self, ctx: &egui::Context) {
        // Rust: `checked_sub` gives `None` where a plain minus would crash, once it's been longer.
        if let Some(looked) = self.unsaved.looked
            && let Some(rest) = LOOK_EVERY.checked_sub(looked.elapsed())
        {
            // The last change may come right before everything stands still.
            ctx.request_repaint_after(rest);
            return;
        }
        self.unsaved.looked = Some(Instant::now());
        self.unsaved.found = self.has_changes();
        let Some(d) = &self.dataset else { return };
        let mark = if self.unsaved.found { "• " } else { "" };
        let title = format!("{mark}{} - mul.apin", d.title);
        if self.unsaved.title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.unsaved.title = title;
        }
    }

    /// Show another network, after asking about unsaved changes.
    pub(super) fn load(&mut self, ctx: &egui::Context, source: Source) {
        if self.has_changes() {
            self.leaving = Some(Leaving::Open(source));
        } else {
            self.start_loading(ctx, source);
        }
    }

    /// Keep the session when the window closes. Only if that fails is there a question.
    pub(super) fn keep_when_closing(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if let Err(e) = self.keep_session()
            && self.has_changes()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.error = Some(e);
            self.leaving = Some(Leaving::Quit);
        }
    }

    /// Carry on with what was held up, now that the changes are dealt with.
    pub(super) fn leave(&mut self, ctx: &egui::Context) {
        if self.has_changes() {
            return;
        }
        match self.leaving.take() {
            Some(Leaving::Open(source)) => self.start_loading(ctx, source),
            Some(Leaving::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
    }

    /// Ask what to do about unsaved changes.
    pub(super) fn ask_to_save(&mut self, ctx: &egui::Context) {
        if self.leaving.is_none() || self.saving.is_some() {
            return;
        }
        let (mut save, mut drop, mut cancel) = (false, false, false);
        let question = egui::Modal::new(egui::Id::unique("unsaved changes")).show(ctx, |ui| {
            ui.heading("Save your changes?");
            ui.label("They haven't been saved in a project yet, and would be lost.");
            if let Some(e) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                save = ui.button("Save").clicked();
                drop = ui.button("Don't save").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if save {
            // Carries on once it's saved.
            self.save(ctx, false);
        } else if drop {
            let now = self.worth_keeping();
            self.count_as_saved(now);
            self.leave(ctx);
        } else if cancel || question.should_close() {
            self.leaving = None;
        }
    }

    /// What to open without being told: the last session, if there is one.
    pub(super) fn last_session() -> Option<Source> {
        let (file, is_unsaved) = Sessions::find()?.last()?;
        Some(Source::Kept(file, is_unsaved))
    }

    /// Something else is opened from the start. Unsaved work of the last session waits in
    /// the File menu.
    pub(super) fn set_session_aside(&mut self) {
        let Some(sessions) = Sessions::find() else {
            return;
        };
        match sessions.set_aside(None) {
            Ok(Some(title)) => {
                let text = format!("{title} wasn't saved. It's in File > Unsaved Sessions.");
                self.message = Some(text);
            }
            Ok(None) => {}
            Err(e) => self.error = Some(format!("Can't set the last session aside: {e}")),
        }
    }

    /// See which unsaved sessions there are.
    pub(super) fn list_sessions(&mut self) {
        self.session.aside = Sessions::find().map_or(Vec::new(), |s| s.aside());
    }

    /// The last session can't be opened. Start with the sample, and don't try again.
    pub(super) fn give_up_on_session(&mut self, ctx: &egui::Context, file: &Path, error: &str) {
        let file = rescue::put_away(file);
        self.start_loading(ctx, Source::Sample(self.sample.clone()));
        let place = file.display();
        self.error = Some(format!(
            "{error}. Here's the sample instead. The session is still there, in {place}."
        ));
    }

    /// Keep everything the way it is, for the next start.
    pub(super) fn keep_session(&mut self) -> Result<(), String> {
        // What was only measured isn't somebody's work.
        if self.quit_after_bench || self.session.is_done {
            return Ok(());
        }
        let Some(d) = &self.dataset else {
            return Ok(());
        };
        let sessions =
            Sessions::find().ok_or("Can't keep the session: there's no folder for it")?;
        let is_unsaved = d.rescued || self.worth_keeping() != self.unsaved.saved;
        let mut view = self.view_to_save();
        let files = d.files.as_ref().and_then(|f| f.source.as_deref());
        let saved_at = d.saved_at.as_deref();
        rescue::describe(&mut view, &d.title, saved_at, files, d.in_git.as_deref());
        let (network, history) = d.as_saved()();
        let repository = d.files.as_ref().map(|f| &*f.repository);
        let kept = sessions.keep(self.session.ours.as_ref(), is_unsaved, |file| {
            let history = history.as_deref();
            da_io::project::save(file, &network, &d.places, &view, history, repository)
        });
        self.session.ours = Some(kept.map_err(|e| format!("Can't keep the session: {e}"))?);
        self.session.is_done = true;
        Ok(())
    }
}

/// Whether two sessions differ in nothing but a Git tool, and where tools are.
fn is_same_without_git(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> bool {
    let is_graph = |name: &str| name.starts_with(GRAPH);
    let rest = |view: &BTreeMap<String, String>| {
        let mut view = view.clone();
        view.retain(|name, _| !is_graph(name));
        view
    };
    let steps = |view: &BTreeMap<String, String>| {
        let filter: Option<Filter> = view.get(GRAPH).and_then(|text| toml::from_str(text).ok());
        let filter = filter.unwrap_or_default();
        let is_git = |step: &Step| matches!(step, Step::History(_));
        let (git, others): (Vec<_>, Vec<_>) =
            filter.tools.into_iter().partition(|t| is_git(&t.step));
        let others = others.into_iter().map(|t| (t.step, t.color));
        // A tool put into a wire makes one more of it.
        let wires = filter.wires.len().saturating_sub(git.len());
        (others.collect::<Vec<_>>(), wires)
    };
    rest(a) == rest(b) && steps(a) == steps(b)
}

/// How long ago something was, roughly.
pub(super) fn ago(at: SystemTime) -> String {
    let seconds = at.elapsed().map_or(0, |e| e.as_secs());
    let (count, unit) = match seconds {
        0..60 => return "just now".into(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        _ => (seconds / 86_400, "day"),
    };
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{s} ago")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_around_is_no_change() {
        let view = |entries: &[(&str, &str)]| -> BTreeMap<String, String> {
            let entries = entries.iter().map(|(a, b)| (a.to_string(), b.to_string()));
            without_passing(entries.collect())
        };
        let before = view(&[("camera", "1"), ("version", "2"), ("color by", "area")]);
        let moved = [
            ("camera", "5"),
            ("version", "3"),
            ("selected", "a"),
            ("layers outdated", "true"),
            ("color by", "area"),
        ];
        assert_eq!(before, view(&moved));
        assert_ne!(before, view(&[("color by", "folder")]));
        assert_ne!(before, view(&[("color by", "area"), ("pin 0", "a")]));
    }

    #[test]
    fn adding_git_is_no_change() {
        use da_analysis::filter::{Placed, Wire};

        let view = |steps: &[Step], wires: usize, scale: &str| {
            let wire = Wire {
                from: 0,
                to: 1,
                input: 0,
            };
            let filter = Filter {
                tools: steps
                    .iter()
                    .map(|s| Placed::new([0.0; 2], s.clone()))
                    .collect(),
                wires: vec![wire; wires],
            };
            BTreeMap::from([
                (GRAPH.to_string(), toml::to_string(&filter).unwrap()),
                ("scale".to_string(), scale.to_string()),
            ])
        };
        let before = view(&[Step::Data, Step::Layout], 1, "1");
        let git = Step::History("Git".into());
        let same = |now| is_same_without_git(&now, &before);
        assert!(same(view(&[Step::Data, Step::Layout, git.clone()], 2, "1")));
        assert!(!same(view(
            &[Step::Data, Step::Layout, git.clone()],
            2,
            "3"
        )));
        assert!(!same(view(
            &[Step::Data, Step::Layout, git.clone()],
            1,
            "1"
        )));
        assert!(!same(view(&[Step::Data, git], 2, "1")));
    }

    #[test]
    fn says_how_long_ago() {
        let before = |seconds| ago(SystemTime::now() - Duration::from_secs(seconds));
        assert_eq!(before(5), "just now");
        assert_eq!(before(70), "1 minute ago");
        assert_eq!(before(7_300), "2 hours ago");
        assert_eq!(before(90_000), "1 day ago");
    }
}
