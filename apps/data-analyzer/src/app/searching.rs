//! Searching inside files, for boxes in the node graph. The files are read once, in the
//! background, as soon as there's a box for it. Then every search is quick enough to
//! follow what's being typed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use da_analysis::filter::{Outcome, Search};
use da_repo::search::{Finder, Line, Query, Texts};
use eframe::egui;
use egui_snarl::NodeId;

use super::App;
use super::analyses::Listed;
use super::looks::{Controls, Wish};
use super::words::{count_of, with_commas};
use crate::dataset::Dataset;
use crate::jobs::{Job, on_spare_cores};
use crate::sources;

/// Search once nothing was typed for this long.
const PAUSE: Duration = Duration::from_millis(250);
/// Keep showing what was found before for this long, so that the picture doesn't
/// flicker while somebody types.
const PATIENCE: Duration = Duration::from_secs(1);
/// Most lines in the list. The rest are only counted.
const MOST_LINES: u32 = 5_000;

/// Where a text was found.
struct Found {
    finder: Finder,
    /// Files, and how many lines have it.
    files: Vec<(u32, u32)>,
}

/// Files being read in the background.
struct Reading {
    job: Job<Texts>,
    /// How many are done, and how many there are.
    done: Arc<[AtomicUsize; 2]>,
    stop: Arc<AtomicBool>,
}

/// A search going on in the background.
struct Looking {
    question: Search,
    job: Job<Found>,
    stop: Arc<AtomicBool>,
}

// Nobody is waiting any more, so don't keep the processor busy.
impl Drop for Reading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The lines in the list beside the graph, and what they were found by.
struct Shown {
    question: Search,
    passed: Vec<bool>,
    rows: Vec<Row>,
    /// Files and lines that aren't in the list.
    left_out: (usize, u32),
}

/// One row of the list.
enum Row {
    File(u32, u32),
    /// A line, and the file it's in.
    Line(u32, Line),
}

/// The files that can be searched, and what was found in them.
#[derive(Default)]
pub(super) struct Searching {
    texts: Option<Arc<Texts>>,
    reading: Option<Reading>,
    /// Why the files can't be read.
    problem: Option<String>,
    looking: Option<Looking>,
    found: HashMap<Search, Result<Found, String>>,
    /// The same, the way the filter wants it.
    answers: Arc<HashMap<Search, Outcome>>,
    /// What the boxes ask, and since when.
    questions: Vec<Search>,
    since: Option<Instant>,
    shown: Option<Shown>,
}

impl Searching {
    pub fn answers(&self) -> Arc<HashMap<Search, Outcome>> {
        self.answers.clone()
    }

    /// Whether answers are about to change, so it's better to wait for them.
    pub fn is_nearly_there(&self) -> bool {
        let is_new = self.since.is_some_and(|s| s.elapsed() < PATIENCE);
        let mut questions = self.questions.iter();
        is_new && self.texts.is_some() && questions.any(|q| !self.found.contains_key(q))
    }

    /// Give the answers in the form that the filter needs.
    fn answer(&mut self, nodes: usize) {
        let has_it = |found: &Found| {
            let mut nodes = vec![false; nodes];
            found.files.iter().for_each(|f| nodes[f.0 as usize] = true);
            nodes
        };
        let answers = self.found.iter().map(|(question, found)| {
            let outcome = found.as_ref().map(has_it).map_err(String::clone);
            (question.clone(), outcome)
        });
        self.answers = Arc::new(answers.collect());
    }

    /// Start reading all files that are there now.
    fn read(&mut self, ctx: &egui::Context, d: &Dataset, folder: PathBuf) {
        let has_history = d.files.as_ref().is_some_and(|f| f.system().is_some());
        let commits = d.files.iter().flat_map(|f| &f.repository.commits);
        // Whatever was committed since isn't in this network.
        let time = commits.map(|c| c.time).max();
        let network = d.network.clone();
        let done = Arc::new([AtomicUsize::new(0), AtomicUsize::new(0)]);
        let stop = Arc::new(AtomicBool::new(false));
        let job = Job::start(ctx, {
            let (done, stop, ctx) = (done.clone(), stop.clone(), ctx.clone());
            move || {
                let mut progress = |now: usize, all: usize| {
                    done[0].store(now, Ordering::Relaxed);
                    done[1].store(all, Ordering::Relaxed);
                    if now.is_multiple_of(256) {
                        ctx.request_repaint();
                    }
                    !stop.load(Ordering::Relaxed)
                };
                Texts::read(&folder, &network.names, has_history, time, &mut progress)
                    .map_err(|e| format!("Can't read {}: {e}", folder.display()))
            }
        });
        self.reading = Some(Reading { job, done, stop });
    }

    /// How far reading is, from 0 to 1, if it's going on.
    fn progress(&self) -> Option<f32> {
        let [done, all] = &*self.reading.as_ref()?.done;
        let share = |n: &AtomicUsize| n.load(Ordering::Relaxed) as f32;
        Some(share(done) / share(all).max(1.0))
    }
}

/// Get ready to look for something.
fn finder(question: &Search) -> Result<Finder, String> {
    let query = Query {
        text: question.text.clone(),
        case: question.case,
        words: question.words,
        pattern: question.pattern,
    };
    query.finder()
}

impl App {
    /// Take in what was read and found, and start on what isn't yet.
    pub(super) fn update_searches(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dataset else { return };
        let nodes = d.network.names.len();
        let s = &mut self.searching;
        if let Some(result) = s.reading.as_ref().and_then(|r| r.job.poll()) {
            s.reading = None;
            match result {
                Ok(texts) => s.texts = Some(Arc::new(texts)),
                Err(e) => s.problem = Some(e),
            }
        }
        if let Some(result) = s.looking.as_ref().and_then(|l| l.job.poll())
            && let Some(looking) = s.looking.take()
        {
            // One that was stopped found only some.
            if !looking.stop.load(Ordering::Relaxed) {
                s.found.insert(looking.question.clone(), result);
                s.answer(nodes);
            }
        }

        let boxes = self.boxes.searches();
        let mut questions: Vec<Search> = Vec::new();
        for question in boxes.iter().filter_map(|search| search.question()) {
            if !questions.contains(&question) {
                questions.push(question);
            }
        }
        if questions != s.questions {
            s.found.retain(|question, _| questions.contains(question));
            (s.questions, s.since) = (questions, Some(Instant::now()));
            s.answer(nodes);
        }
        let Some(files) = d.files.as_ref().filter(|_| !boxes.is_empty()) else {
            return;
        };
        let Some(texts) = s.texts.clone() else {
            if let Some(folder) = &files.source
                && s.reading.is_none()
                && s.problem.is_none()
            {
                s.read(ctx, d, folder.clone());
            }
            return;
        };
        if let Some(looking) = &s.looking {
            if !s.questions.contains(&looking.question) {
                looking.stop.store(true, Ordering::Relaxed);
            }
            let waited = s.since.map_or(PATIENCE, |since| since.elapsed());
            if let Some(rest) = PATIENCE.checked_sub(waited) {
                ctx.request_repaint_after(rest);
            }
            return;
        }
        let next = s.questions.iter().find(|q| !s.found.contains_key(q));
        let Some(question) = next.cloned() else {
            return;
        };
        let waited = s.since.map_or(PAUSE, |since| since.elapsed());
        if let Some(rest) = PAUSE.checked_sub(waited).filter(|r| !r.is_zero()) {
            ctx.request_repaint_after(rest);
            return;
        }
        let finder = match finder(&question) {
            Ok(finder) => finder,
            Err(e) => {
                s.found.insert(question, Err(e));
                s.answer(nodes);
                return;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let job = Job::start(ctx, {
            let stop = stop.clone();
            move || {
                let goes_on = || !stop.load(Ordering::Relaxed);
                let files = on_spare_cores(|| texts.count(&finder, goes_on));
                Ok(Found { finder, files })
            }
        });
        s.looking = Some(Looking {
            question,
            job,
            stop,
        });
    }

    /// Ask where the files of a project are.
    pub(super) fn choose_source(&mut self) {
        let Some(folder) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let Some(d) = &mut self.dataset else { return };
        if let Some(project) = d.saved_at.as_ref().filter(|_| !d.rescued) {
            sources::remember(project, &folder);
        }
        if let Some(files) = &mut d.files {
            files.set_source(Some(folder));
            self.boxes.offers = files.offers();
        }
        self.history_refused = false;
        self.searching = Searching::default();
    }

    /// Every line that a box found, in the files that it passes on.
    pub(super) fn lines_found(&mut self, ui: &mut egui::Ui, node: NodeId) {
        let search = self.boxes.search_in(node).cloned();
        let title = search.as_ref().map_or("Search", |s| s.text.as_str());
        if super::panel::closing_title(ui, title, "Close this list") {
            self.analyses.listed = None;
        }
        let question = search.filter(|s| !s.not).and_then(|s| s.question());
        let (Some(question), Some(d), Some(passed)) =
            (question, &self.dataset, self.boxes.passed(node))
        else {
            ui.weak("There are no lines to show.");
            return;
        };
        let s = &mut self.searching;
        let (Some(texts), Some(Ok(found))) = (&s.texts, s.found.get(&question)) else {
            ui.weak("Not searched yet.");
            return;
        };
        let is_same = |s: &&Shown| s.question == question && s.passed == *passed;
        if s.shown.as_ref().filter(is_same).is_none() {
            let names = &d.network.names;
            s.shown = Some(Shown::new(texts, names, found, question, passed));
        }
        let Some(shown) = &s.shown else { return };
        let (files, lines) = shown.left_out;
        if files > 0 {
            let files = count_of(files, "more file");
            ui.weak(format!(
                "And {} in {files}.",
                count_of(lines as usize, "line")
            ));
        }
        if texts.unread > 0 {
            let unread = count_of(texts.unread, "file");
            ui.weak(format!("Not searched: {unread}"))
                .on_hover_text("They aren't text, or are larger than 2 MB.");
        }
        let mut go_to = None;
        let height = ui.text_style_height(&egui::TextStyle::Body);
        egui::ScrollArea::both()
            .id_salt("lines found")
            .auto_shrink(false)
            .show_rows(ui, height, shown.rows.len(), |ui, range| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for row in &shown.rows[range] {
                    let (file, response) = match row {
                        Row::File(file, count) => {
                            let name = &d.network.names[*file as usize];
                            let text = format!("{name} ({})", with_commas(u64::from(*count)));
                            (file, ui.link(text))
                        }
                        Row::Line(file, line) => {
                            let label = egui::Label::new(highlighted(ui, line));
                            (file, ui.add(label.sense(egui::Sense::click())))
                        }
                    };
                    if response.on_hover_text("Go to this file").clicked() {
                        go_to = Some(*file);
                    }
                }
            });
        if let Some(file) = go_to {
            self.go_to(file);
        }
    }
}

impl Shown {
    fn new(
        texts: &Texts,
        names: &[String],
        found: &Found,
        question: Search,
        passed: &[bool],
    ) -> Self {
        let files = found.files.iter().filter(|f| passed[f.0 as usize]);
        let mut files: Vec<_> = files.copied().collect();
        files.sort_unstable_by_key(|f| &names[f.0 as usize]);
        let (mut rows, mut count, mut left_out) = (Vec::new(), 0, (0, 0));
        for (file, lines) in files {
            if count >= MOST_LINES {
                left_out = (left_out.0 + 1, left_out.1 + lines);
                continue;
            }
            rows.push(Row::File(file, lines));
            let most = (MOST_LINES - count) as usize;
            let shown = texts.lines(&found.finder, file, most);
            count += shown.len() as u32;
            rows.extend(shown.into_iter().map(|line| Row::Line(file, line)));
        }
        Self {
            question,
            passed: passed.to_vec(),
            rows,
            left_out,
        }
    }
}

/// A line of a file, with its number before it and what was found standing out.
fn highlighted(ui: &egui::Ui, line: &Line) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let visuals = ui.visuals();
    let format = |colour| egui::TextFormat::simple(font.clone(), colour);
    let mut job = egui::text::LayoutJob::default();
    let number = format!("{:>5}  ", line.number);
    job.append(&number, 0.0, format(visuals.weak_text_color()));
    let (before, rest) = line.text.split_at(line.found.start);
    let (found, after) = rest.split_at(line.found.len());
    job.append(before, 0.0, format(visuals.text_color()));
    job.append(found, 0.0, format(visuals.warn_fg_color));
    job.append(after, 0.0, format(visuals.text_color()));
    job
}

impl Controls<'_> {
    /// What to look for inside files, and how much of it there is.
    pub fn search(
        &mut self,
        ui: &mut egui::Ui,
        node: NodeId,
        search: &mut Search,
        passed: Option<&Vec<bool>>,
    ) {
        let Some(files) = &self.dataset.files else {
            ui.weak("Needs files: open a folder or repository");
            return;
        };
        let input = egui::TextEdit::singleline(&mut search.text);
        let input = ui.add(input.hint_text("text in files").desired_width(230.0));
        if std::mem::take(&mut self.focus_search) {
            input.request_focus();
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut search.not, "not")
                .on_hover_text("Keep the files without it");
            ui.checkbox(&mut search.case, "case")
                .on_hover_text("Capitals matter");
            ui.checkbox(&mut search.words, "word")
                .on_hover_text("Only whole words");
            ui.checkbox(&mut search.pattern, "pattern")
                .on_hover_text("It's a regular expression, such as TODO|FIXME");
        });
        let s = self.searching;
        let warning = ui.visuals().warn_fg_color;
        if let Some(done) = s.progress() {
            let bar = egui::ProgressBar::new(done).text("Reading files");
            ui.add(bar.desired_width(230.0));
            return;
        }
        if files.source.is_none() || s.problem.is_some() {
            match &s.problem {
                Some(problem) => ui.colored_label(warning, problem),
                None => ui.weak("Where are these files?"),
            };
            if ui.button("Choose Folder").clicked() {
                self.wish = Some(Wish::ChooseSource);
            }
            return;
        }
        let Some(question) = search.question() else {
            return;
        };
        match s.found.get(&question) {
            None => {
                ui.weak("Searching");
            }
            Some(Err(problem)) => {
                ui.colored_label(warning, problem);
            }
            Some(Ok(found)) if !search.not => {
                let is_in = |f: &&(u32, u32)| passed.is_some_and(|p| p[f.0 as usize]);
                let lines = found.files.iter().filter(is_in).map(|f| f.1 as usize);
                let (files, lines) = lines.fold((0, 0), |(f, l), more| (f + 1, l + more));
                ui.horizontal(|ui| {
                    if files == 0 {
                        ui.weak("Nothing found");
                        return;
                    }
                    let lines = count_of(lines, "line");
                    ui.weak(format!("{lines} in {}", count_of(files, "file")));
                    if ui.button("Show All").clicked() {
                        self.wish = Some(Wish::List(Listed::Search(node)));
                    }
                });
            }
            Some(Ok(_)) => {}
        }
        // Files as they are now, while the picture may be of another time.
        let versions = self.dataset.versions.as_ref();
        if versions.is_some_and(|v| v.now + 1 < v.history.versions.len()) {
            ui.weak("In the files of the latest version");
        }
    }
}
