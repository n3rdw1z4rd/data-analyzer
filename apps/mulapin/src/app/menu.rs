//! The menus, and every command in them. Shortcuts come from the same list, and so
//! could a menu bar that the system draws.

use eframe::egui::{self, AtomExt, Key, KeyboardShortcut, Modifiers};

use super::App;
use super::analyses::Listed;
use super::histories;
use super::several::MAX_PINS;
use super::unsaved::ago;
use super::windows::Window;
use super::work::Tab;
use crate::dataset::{EXAMPLES, Source};

/// Where the guide is.
pub(super) const GUIDE: &str = "https://n3rdw1z4rd.github.io/mulapin/";

/// Something to do, from a menu or with a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Open,
    OpenFolder,
    LoadHistory,
    Save,
    SaveAs,
    /// Use a node graph from a file with the data that's open.
    OpenGraph,
    SaveGraph,
    Quit,
    Find,
    SearchFiles,
    ClearSelection,
    PinSelection,
    BringBackPin,
    CopyPins,
    /// List the pins beside the node graph.
    ListPins,
    Fit,
    /// Move through the network instead of around it.
    Fly,
    Toggle(Switch),
    /// Show one of the tabs of the Work Panel.
    Tab(Tab),
    /// Open one of the small windows.
    Show(Window),
    Guide,
}

/// Something that's on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    Selection,
    Work,
    Fill,
    Names,
    FrameSelection,
    Orbit,
}

/// One line of a menu.
enum Item {
    Do(Command),
    /// Files that were opened before.
    Recent,
    /// Sessions that weren't saved before something else was opened.
    Unsaved,
    /// What comes with the app.
    Examples,
    Line,
}

use Command as C;
use Item::{Do, Examples, Line, Recent, Unsaved};

/// The menus from left to right, and what's in them.
const MENUS: &[(&str, &[Item])] = &[
    (
        "File",
        &[
            Do(C::Open),
            Do(C::OpenFolder),
            Recent,
            Unsaved,
            Do(C::LoadHistory),
            Line,
            Do(C::Save),
            Do(C::SaveAs),
            Line,
            Do(C::OpenGraph),
            Do(C::SaveGraph),
            Line,
            Do(C::Show(Window::Sample)),
            Examples,
            Line,
            Do(C::Show(Window::Settings)),
            Line,
            Do(C::Quit),
        ],
    ),
    (
        "Edit",
        &[
            Do(C::Find),
            Do(C::SearchFiles),
            Do(C::ClearSelection),
            Line,
            Do(C::PinSelection),
            Do(C::BringBackPin),
            Do(C::CopyPins),
        ],
    ),
    (
        "View",
        &[
            Do(C::Fit),
            Do(C::Fly),
            Do(C::Toggle(Switch::Orbit)),
            Do(C::Toggle(Switch::FrameSelection)),
            Line,
            Do(C::Toggle(Switch::Selection)),
            Do(C::Toggle(Switch::Work)),
            Do(C::Toggle(Switch::Fill)),
            Do(C::Toggle(Switch::Names)),
            Line,
            Do(C::Tab(Tab::Graph)),
            Do(C::Tab(Tab::Table)),
            Do(C::ListPins),
        ],
    ),
    (
        "Help",
        &[
            Do(C::Show(Window::Controls)),
            Do(C::Guide),
            Line,
            Do(C::Show(Window::About)),
        ],
    ),
];

impl Command {
    fn title(self) -> &'static str {
        match self {
            C::Open => "Open…",
            C::OpenFolder => "Open Folder…",
            C::LoadHistory => "Load Its History",
            C::Save => "Save",
            C::SaveAs => "Save As…",
            C::OpenGraph => "Open Node Graph…",
            C::SaveGraph => "Save Node Graph…",
            C::Quit => "Quit",
            C::Find => "Find",
            C::SearchFiles => "Search Inside Files",
            C::ClearSelection => "Clear Selection",
            C::PinSelection => "Pin Selection",
            C::BringBackPin => "Bring Back Last Pin",
            C::CopyPins => "Copy Pins and Notes",
            C::ListPins => "Pins and Notes",
            C::Fit => "Fit",
            C::Fly => "Fly",
            C::Toggle(switch) => match switch {
                Switch::Selection => "Inspector",
                Switch::Work => "Work Panel",
                Switch::Fill => "Fill the Window With It",
                Switch::Names => "Names",
                Switch::FrameSelection => "Frame the Selection",
                Switch::Orbit => "Orbit",
            },
            C::Tab(tab) => tab.title(),
            C::Show(Window::Settings) => "Settings…",
            C::Show(Window::About) => "About mul.apin",
            C::Show(Window::Sample) => "Generate Sample Data…",
            C::Show(window) => window.title(),
            C::Guide => "Guide on the Web",
        }
    }

    /// The keys for it, with Command on a Mac and Control elsewhere.
    fn shortcut(self) -> Option<KeyboardShortcut> {
        let command = |key| Some(KeyboardShortcut::new(Modifiers::COMMAND, key));
        let shift = |key| {
            let both = Modifiers::COMMAND | Modifiers::SHIFT;
            Some(KeyboardShortcut::new(both, key))
        };
        match self {
            C::Open => command(Key::O),
            C::OpenFolder => shift(Key::O),
            C::Save => command(Key::S),
            C::SaveAs => shift(Key::S),
            C::Quit => command(Key::Q),
            C::Show(Window::Settings) => command(Key::Comma),
            C::Find => command(Key::F),
            C::SearchFiles => shift(Key::F),
            C::Tab(Tab::Graph) => command(Key::G),
            C::Toggle(Switch::Work) => command(Key::B),
            // Like Get Info on a Mac.
            C::Toggle(Switch::Selection) => command(Key::I),
            _ => None,
        }
    }

    /// What it says on the right of the menu. Three of them work only while nothing is
    /// being typed, so the 3D view looks after those.
    pub(super) fn keys(self, ctx: &egui::Context) -> String {
        match self {
            C::Fit => "F".into(),
            C::Fly => ctx.format_shortcut(&KeyboardShortcut::new(Modifiers::SHIFT, Key::F)),
            C::ClearSelection => "Esc".into(),
            _ => self
                .shortcut()
                .map_or(String::new(), |s| ctx.format_shortcut(&s)),
        }
    }
}

impl App {
    /// The menu bar.
    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut chosen = None;
        let mut reopen = None;
        let mut go_on = None;
        let mut example = None;
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, items) in MENUS {
                ui.menu_button(*title, |ui| {
                    ui.set_min_width(230.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    for item in *items {
                        match item {
                            Line => {
                                ui.separator();
                            }
                            Recent => self.recent_menu(ui, &mut reopen),
                            Unsaved => self.unsaved_menu(ui, &mut go_on),
                            Examples => {
                                ui.add_enabled_ui(!self.busy(), |ui| {
                                    ui.menu_button("Examples", |ui| {
                                        for (title, source) in EXAMPLES {
                                            if ui.button(title).clicked() {
                                                example = Some(source);
                                            }
                                        }
                                    });
                                });
                            }
                            Do(command) => {
                                if self.menu_line(ui, *command) {
                                    chosen = Some(*command);
                                }
                            }
                        }
                    }
                });
            }
        });
        if let Some(command) = chosen {
            self.run(&ctx, command);
        }
        if let Some(path) = reopen {
            self.load(&ctx, Source::File(path));
        }
        if let Some(file) = go_on {
            self.load(&ctx, Source::Kept(file, true));
        }
        if let Some(source) = example {
            self.load(&ctx, source);
        }
    }

    /// One command in a menu. Returns whether it was clicked.
    fn menu_line(&self, ui: &mut egui::Ui, command: Command) -> bool {
        let title = command.title();
        let button = match command {
            Command::Toggle(switch) => {
                let mark = if self.is_on(switch) { "●" } else { "" };
                // As wide either way, so that titles line up. The font has no check mark.
                egui::Button::new((mark.atom_size(egui::vec2(14.0, 14.0)), title))
            }
            _ => egui::Button::new(title),
        };
        let button = button.shortcut_text(command.keys(ui.ctx()));
        let can = self.can(command);
        let line = ui.add_enabled(can.is_ok(), button);
        // Say why not, rather than leave people guessing.
        line.on_disabled_hover_text(can.err().unwrap_or_default())
            .clicked()
    }

    /// Files that were opened before, latest first.
    fn recent_menu(&mut self, ui: &mut egui::Ui, reopen: &mut Option<std::path::PathBuf>) {
        let can_open = !self.busy() && !self.recent.list().is_empty();
        ui.add_enabled_ui(can_open, |ui| {
            ui.menu_button("Open Recent", |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for path in self.recent.list() {
                    let line = egui::Button::new(path.display().to_string());
                    if ui.add_enabled(path.exists(), line).clicked() {
                        *reopen = Some(path.clone());
                    }
                }
                ui.separator();
                if ui.button("Clear This List").clicked() {
                    self.recent.clear();
                }
            });
        });
    }

    /// Unsaved sessions that were set aside, latest first. Only there if there are any.
    fn unsaved_menu(&self, ui: &mut egui::Ui, go_on: &mut Option<std::path::PathBuf>) {
        let ours = self.session.ours.as_ref().map(|k| &k.file);
        let others = self.session.aside.iter();
        let others = others.filter(|a| Some(&a.file) != ours && a.file.exists());
        let others: Vec<_> = others.collect();
        if others.is_empty() {
            return;
        }
        ui.add_enabled_ui(!self.busy(), |ui| {
            ui.menu_button("Unsaved Sessions", |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                for aside in others {
                    let when = aside.at.map_or(String::new(), ago);
                    let line = egui::Button::new(&aside.title).shortcut_text(when);
                    if ui.add(line).clicked() {
                        *go_on = Some(aside.file.clone());
                    }
                }
            });
        });
    }

    fn is_on(&self, switch: Switch) -> bool {
        match switch {
            Switch::Selection => self.inspector.shown,
            Switch::Work => self.work.shown,
            Switch::Fill => self.work.fills,
            Switch::Names => self.show_names,
            Switch::FrameSelection => self.auto_frame,
            Switch::Orbit => self.turning,
        }
    }

    /// Whether a command makes sense now, or why it doesn't.
    pub(super) fn can(&self, command: Command) -> Result<(), &'static str> {
        // Rust: `then_some(()).ok_or(..)` turns a yes or no into a `Result`, which `?`
        // can then return early from.
        let need = |yes: bool, or: &'static str| yes.then_some(()).ok_or(or);
        match command {
            C::Quit
            | C::Guide
            | C::Tab(_)
            | C::Toggle(_)
            | C::Show(Window::Controls | Window::Settings | Window::About) => {
                return Ok(());
            }
            C::Open | C::OpenFolder | C::Show(Window::Sample) => {
                return need(!self.busy(), "Wait until the file is open or saved");
            }
            _ => {}
        }
        let d = self.dataset.as_ref().ok_or("Nothing is open")?;
        match command {
            C::LoadHistory => {
                let why = "Only for a folder under version control, or a file in a Git repository";
                need(histories::can_load(d), why)?;
            }
            C::Toggle(_) => need(d.files.is_some(), "Only for a folder or repository")?,
            C::SearchFiles => need(d.files.is_some(), "Only for a folder or repository")?,
            C::ClearSelection => need(self.has_selection(), "Nothing is selected")?,
            C::PinSelection => {
                need(self.has_selection(), "Select a node or folder first")?;
                let count = self.several.nodes.len();
                need(count <= MAX_PINS, "That's too many to pin at once")?;
            }
            C::BringBackPin => need(d.pins.removed().is_some(), "No pin was taken out")?,
            C::CopyPins => need(!d.pins.list().is_empty(), "There are no pins")?,
            _ => {}
        }
        let changes = [C::LoadHistory, C::Save, C::SaveAs, C::OpenGraph];
        need(
            !changes.contains(&command) || !self.busy(),
            "Wait until the file is open or saved",
        )
    }

    /// Do what was chosen.
    pub(super) fn run(&mut self, ctx: &egui::Context, command: Command) {
        match command {
            C::Open => self.choose_file(ctx),
            C::OpenFolder => self.choose_folder(ctx),
            C::LoadHistory => self.load_history(ctx),
            C::Save => self.save(ctx, false),
            C::SaveAs => self.save(ctx, true),
            C::OpenGraph => self.choose_graph(),
            C::SaveGraph => self.save_graph(),
            // Keeps the session first.
            C::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            C::Tab(tab) => self.show_tab(tab),
            C::Find => {
                self.show_tab(Tab::Table);
                if let Some(table) = &mut self.table {
                    table.focus_search = true;
                }
            }
            C::SearchFiles => {
                self.tools.start_search();
                self.show_tab(Tab::Graph);
            }
            C::ClearSelection => self.clear_selection(),
            C::PinSelection => {
                self.pin_selection();
                self.inspector.shown = true;
                // That's where the note of a single one is.
                self.inspector.open |= self.chosen().is_some();
            }
            C::BringBackPin => {
                if let Some(d) = &mut self.dataset {
                    d.pins.undo();
                }
                self.show_list(Listed::Pins);
            }
            C::ListPins => self.show_list(Listed::Pins),
            C::CopyPins => {
                if let Some(d) = &self.dataset {
                    ctx.copy_text(d.pins.as_text(&d.network, d.folders(), &d.title));
                }
            }
            C::Fit => self.fit(),
            C::Fly => self.take_off(ctx),
            C::Toggle(switch) => {
                let on = match switch {
                    Switch::Selection => &mut self.inspector.shown,
                    Switch::Work => &mut self.work.shown,
                    Switch::Fill => &mut self.work.fills,
                    Switch::Names => &mut self.show_names,
                    Switch::FrameSelection => &mut self.auto_frame,
                    Switch::Orbit => &mut self.turning,
                };
                *on = !*on;
                if switch == Switch::Fill && self.work.fills {
                    self.work.shown = true;
                }
            }
            C::Show(window) => self.window = Some(window),
            C::Guide => ctx.open_url(egui::OpenUrl::new_tab(GUIDE)),
        }
    }

    /// Run the command whose keys were pressed, if any.
    pub(super) fn run_shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = shortcuts()
            .into_iter()
            .find(|(_, keys)| ctx.input_mut(|i| i.consume_shortcut(keys)));
        if let Some((command, _)) = pressed
            && self.can(command).is_ok()
        {
            self.run(ctx, command);
        }
    }
}

/// Every command with keys. Those with Shift come first, because without it they'd
/// count as pressed too.
fn shortcuts() -> Vec<(Command, KeyboardShortcut)> {
    let items = MENUS.iter().flat_map(|(_, items)| items.iter());
    let mut all: Vec<_> = items
        .filter_map(|item| match item {
            Do(command) => Some((*command, command.shortcut()?)),
            _ => None,
        })
        .collect();
    all.sort_by_key(|(_, keys)| !keys.modifiers.shift);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_commands_share_keys_or_a_title() {
        let all = shortcuts();
        for (i, (a, keys)) in all.iter().enumerate() {
            for (b, others) in &all[i + 1..] {
                assert_ne!(keys, others, "{a:?} and {b:?}");
            }
        }
        for (menu, items) in MENUS {
            let mut titles: Vec<&str> = items
                .iter()
                .filter_map(|item| match item {
                    Do(command) => Some(command.title()),
                    _ => None,
                })
                .collect();
            let count = titles.len();
            titles.sort_unstable();
            titles.dedup();
            assert_eq!(titles.len(), count, "{menu}");
        }
    }

    #[test]
    fn shift_is_tried_first() {
        let all = shortcuts();
        let at = |command| all.iter().position(|(c, _)| *c == command);
        assert!(at(C::OpenFolder) < at(C::Open));
        assert!(at(C::SaveAs) < at(C::Save));
    }

    #[test]
    fn every_tab_is_in_a_menu() {
        for tab in Tab::ALL {
            let mut items = MENUS.iter().flat_map(|(_, items)| items.iter());
            assert!(
                items.any(|i| matches!(i, Do(Command::Tab(t)) if *t == tab)),
                "{tab:?}"
            );
        }
    }

    #[test]
    fn every_window_is_in_a_menu() {
        for window in Window::ALL {
            let is_there = MENUS.iter().flat_map(|(_, items)| items.iter());
            let mut is_there =
                is_there.filter(|i| matches!(i, Do(Command::Show(w)) if *w == window));
            assert!(is_there.next().is_some(), "{window:?}");
        }
    }
}
