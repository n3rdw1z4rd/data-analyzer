//! The menus, and every command in them. Shortcuts come from the same list, and so
//! could a menu bar that the system draws.

use eframe::egui::{self, AtomExt, Key, KeyboardShortcut, Modifiers};

use super::App;
use super::boxes::Tab;
use super::tools::Tool;
use crate::dataset::Source;
use crate::product::About;

/// Where the guide is.
const GUIDE: &str = "https://n3rdw1z4rd.github.io/data-analyzer/";

/// Something to do, from a menu or with a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Open,
    OpenFolder,
    LoadHistory,
    Save,
    SaveAs,
    Quit,
    Find,
    ClearSelection,
    PinSelection,
    BringBackPin,
    CopyPins,
    RemoveRuleLinks,
    Fit,
    Toggle(Switch),
    ByLinks,
    ByFolder,
    OnGlobe,
    InLayers,
    /// Show the node graph at the bottom.
    NodeGraph,
    /// Show one of the tools on the left.
    Show(Tool),
    Guide,
}

/// Something that's on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    Tools,
    Selection,
    Table,
    Legend,
    Names,
    FrameSelection,
    Orbit,
}

/// One line of a menu.
enum Item {
    Do(Command),
    /// Files that were opened before.
    Recent,
    Line,
}

use Command as C;
use Item::{Do, Line, Recent};

/// The menus from left to right, and what's in them.
const MENUS: &[(&str, &[Item])] = &[
    (
        "File",
        &[
            Do(C::Open),
            Do(C::OpenFolder),
            Recent,
            Do(C::LoadHistory),
            Line,
            Do(C::Save),
            Do(C::SaveAs),
            Line,
            Do(C::Show(Tool::Sample)),
            Line,
            Do(C::Quit),
        ],
    ),
    (
        "Edit",
        &[
            Do(C::Find),
            Do(C::ClearSelection),
            Line,
            Do(C::PinSelection),
            Do(C::BringBackPin),
            Do(C::CopyPins),
            Line,
            Do(C::RemoveRuleLinks),
        ],
    ),
    (
        "View",
        &[
            Do(C::Fit),
            Do(C::Toggle(Switch::Orbit)),
            Do(C::Toggle(Switch::FrameSelection)),
            Line,
            Do(C::Toggle(Switch::Tools)),
            Do(C::Toggle(Switch::Selection)),
            Do(C::Toggle(Switch::Table)),
            Do(C::Toggle(Switch::Legend)),
            Do(C::Toggle(Switch::Names)),
            Line,
            Do(C::Show(Tool::Drawing)),
        ],
    ),
    (
        "Arrange",
        &[
            Do(C::ByLinks),
            Do(C::ByFolder),
            Do(C::OnGlobe),
            Do(C::InLayers),
            Line,
            Do(C::Show(Tool::Axes)),
        ],
    ),
    (
        "Analyze",
        &[
            Do(C::Show(Tool::Network)),
            Do(C::Show(Tool::Files)),
            Line,
            Do(C::NodeGraph),
            Do(C::Show(Tool::Communities)),
            Do(C::Show(Tool::KeyNodes)),
            Do(C::Show(Tool::Odd)),
            Do(C::Show(Tool::Dependencies)),
            Do(C::Show(Tool::Compare)),
            Line,
            Do(C::Show(Tool::Pins)),
        ],
    ),
    (
        "Help",
        &[
            Do(C::Show(Tool::Controls)),
            Do(C::Guide),
            Line,
            Do(C::Show(Tool::Speed)),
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
            C::Quit => "Quit",
            C::Find => "Find",
            C::ClearSelection => "Clear Selection",
            C::PinSelection => "Pin Selection",
            C::BringBackPin => "Bring Back Last Pin",
            C::CopyPins => "Copy Pins and Notes",
            C::RemoveRuleLinks => "Remove Links From Your Rule",
            C::Fit => "Fit",
            C::Toggle(switch) => match switch {
                Switch::Tools => "Tool Panel",
                Switch::Selection => "Selection Panel",
                Switch::Table => "Table and Node Graph",
                Switch::Legend => "Legend",
                Switch::Names => "Names",
                Switch::FrameSelection => "Frame the Selection",
                Switch::Orbit => "Orbit",
            },
            C::ByLinks => "By Links",
            C::ByFolder => "By Folder",
            C::OnGlobe => "On a Globe",
            C::InLayers => "In Layers",
            C::NodeGraph => "Node Graph",
            C::Show(tool) => tool.title(),
            C::Guide => "Guide on the Web",
        }
    }

    /// Whether an app has it at all.
    fn is_in(self, about: &About) -> bool {
        match self {
            C::OpenFolder | C::ByFolder => about.code.is_some(),
            C::OnGlobe | C::RemoveRuleLinks => about.tables,
            C::Show(tool) => tool.is_in(about),
            _ => true,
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
            C::Find => command(Key::F),
            C::NodeGraph => command(Key::G),
            C::Toggle(Switch::Tools) => command(Key::B),
            _ => None,
        }
    }

    /// What it says on the right of the menu. Two keys work only while nothing is
    /// being typed, so the 3D view looks after those.
    fn keys(self, ctx: &egui::Context) -> String {
        match self {
            C::Fit => "F".into(),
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
        egui::MenuBar::new().ui(ui, |ui| {
            for (title, items) in MENUS {
                ui.menu_button(*title, |ui| {
                    ui.set_min_width(230.0);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    // Lines wait until something comes after them, since an app
                    // may lack what would.
                    let (mut any, mut line) = (false, false);
                    for item in *items {
                        if matches!(item, Do(command) if !command.is_in(self.about)) {
                            continue;
                        }
                        if matches!(item, Line) {
                            line = any;
                            continue;
                        }
                        any = true;
                        if std::mem::take(&mut line) {
                            ui.separator();
                        }
                        match item {
                            Line => {}
                            Recent => self.recent_menu(ui, &mut reopen),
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

    fn is_on(&self, switch: Switch) -> bool {
        match switch {
            Switch::Tools => self.show_tools,
            Switch::Selection => self.show_selection,
            Switch::Table => self.show_table,
            Switch::Legend => self.show_legend,
            Switch::Names => self.show_names,
            Switch::FrameSelection => self.auto_frame,
            Switch::Orbit => self.turning,
        }
    }

    /// Whether a command makes sense now, or why it doesn't.
    fn can(&self, command: Command) -> Result<(), &'static str> {
        // Rust: `then_some(()).ok_or(..)` turns a yes or no into a `Result`, which `?`
        // can then return early from.
        let need = |yes: bool, or: &'static str| yes.then_some(()).ok_or(or);
        need(command.is_in(self.about), "This app doesn't have it")?;
        match command {
            C::Quit
            | C::Guide
            | C::Toggle(_)
            | C::Show(Tool::Controls | Tool::Speed | Tool::Drawing) => return Ok(()),
            C::Open | C::OpenFolder | C::Show(Tool::Sample) => {
                return need(!self.busy(), "Wait until the file is open or saved");
            }
            _ => {}
        }
        let d = self.dataset.as_ref().ok_or("Nothing is open")?;
        match command {
            C::LoadHistory => {
                let can_load = d.in_git.is_some() && d.versions.is_none();
                let only = match self.about.code {
                    Some(_) => "Only for a Cargo.lock in a Git repository",
                    None => "Only for a table in a Git repository",
                };
                need(can_load, only)?;
            }
            C::ClearSelection => need(self.selected.is_some(), "Nothing is selected")?,
            C::PinSelection => need(self.selected.is_some(), "Select a node first")?,
            C::BringBackPin => need(d.pins.removed().is_some(), "No pin was taken out")?,
            C::CopyPins => need(!d.pins.list().is_empty(), "There are no pins")?,
            C::RemoveRuleLinks => {
                need(d.rule.is_some(), "You haven't made any links")?;
                need(!self.rule.is_busy(), "Links are being worked out")?;
            }
            C::ByLinks | C::InLayers => {
                need(!d.draw_links.is_empty(), "There are no links")?;
            }
            C::ByFolder => need(d.extra.is_some(), "Only for a repository or folder")?,
            C::OnGlobe => need(d.coordinates.is_some(), "Needs latitude and longitude")?,
            C::Show(tool) => tool.suits(d)?,
            _ => {}
        }
        let changes = [
            C::LoadHistory,
            C::Save,
            C::SaveAs,
            C::RemoveRuleLinks,
            C::ByLinks,
            C::ByFolder,
            C::OnGlobe,
            C::InLayers,
        ];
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
            // Asks about unsaved pins first.
            C::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            C::NodeGraph => {
                self.show_table = true;
                self.tab = Tab::Graph;
            }
            C::Find => {
                self.show_table = true;
                self.tab = Tab::Table;
                if let Some(table) = &mut self.table {
                    table.focus_search = true;
                }
            }
            C::ClearSelection => self.clear_selection(),
            C::PinSelection => {
                if let Some(node) = self.selected {
                    self.pin(node);
                    // That's where its note is.
                    self.show_selection = true;
                }
            }
            C::BringBackPin => {
                if let Some(d) = &mut self.dataset {
                    d.pins.undo();
                }
                self.show_tool(Tool::Pins);
            }
            C::CopyPins => {
                if let Some(d) = &self.dataset {
                    ctx.copy_text(d.pins.as_text(&d.network, &d.title));
                }
            }
            C::RemoveRuleLinks => self.start_rule(ctx, true),
            C::Fit => self.fit(),
            C::Toggle(switch) => {
                let on = match switch {
                    Switch::Tools => &mut self.show_tools,
                    Switch::Selection => &mut self.show_selection,
                    Switch::Table => &mut self.show_table,
                    Switch::Legend => &mut self.show_legend,
                    Switch::Names => &mut self.show_names,
                    Switch::FrameSelection => &mut self.auto_frame,
                    Switch::Orbit => &mut self.turning,
                };
                *on = !*on;
            }
            C::ByLinks => self.arrange_by_links(ctx),
            C::ByFolder => self.arrange_in_folders(),
            C::OnGlobe => self.arrange_on_globe(),
            C::InLayers => {
                // They have to be found first.
                if !self.arrange_in_layers(ctx) {
                    self.show_tool(Tool::Dependencies);
                }
            }
            C::Show(tool) => self.show_tool(tool),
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
    fn every_tool_is_in_a_menu() {
        for tool in Tool::ALL {
            let is_there = MENUS.iter().flat_map(|(_, items)| items.iter());
            let mut is_there = is_there.filter(|i| matches!(i, Do(Command::Show(t)) if *t == tool));
            assert!(is_there.next().is_some(), "{tool:?}");
        }
    }
}
