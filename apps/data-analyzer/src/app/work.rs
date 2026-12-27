//! The Work Panel: the network, the table and the node graph, at any side of the window.

use eframe::egui;

use super::App;
use super::panel::{CORNER, corner_button};
use crate::rescue;

/// What the panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tab {
    Network,
    Table,
    #[default]
    Graph,
}

impl Tab {
    /// All of them, from left to right.
    pub const ALL: [Tab; 3] = [Tab::Network, Tab::Table, Tab::Graph];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Network => "Network",
            Tab::Table => "Table",
            Tab::Graph => "Node Graph",
        }
    }
}

/// The side of the window that the panel is at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Dock {
    Left,
    Top,
    #[default]
    Bottom,
    Right,
}

/// Room that's always left for the 3D view.
const LEAST_VIEW: f32 = 150.0;
/// Narrower than this, buttons go on a line below the tabs.
const NARROW: f32 = 900.0;
/// Room for one of the buttons that choose the side.
const DOCK_BUTTON: f32 = 22.0;
/// The file that remembers the side, on this computer only.
const KEPT_IN: &str = "work-panel.txt";

impl Dock {
    /// All of them, in the order of their buttons.
    const ALL: [Dock; 4] = [Dock::Left, Dock::Top, Dock::Bottom, Dock::Right];

    /// What it's called, also in the file that remembers it.
    fn word(self) -> &'static str {
        match self {
            Dock::Left => "left",
            Dock::Top => "top",
            Dock::Bottom => "bottom",
            Dock::Right => "right",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dock| dock.word() == word)
    }

    /// Whether the panel is beside the view, not above or below it.
    fn is_beside(self) -> bool {
        matches!(self, Dock::Left | Dock::Right)
    }

    /// The part of `area` at this side: `share` of it, from 0 to 1.
    fn part_of(self, area: egui::Rect, share: f32) -> egui::Rect {
        let mut part = area;
        let size = area.size() * share;
        match self {
            Dock::Left => part.max.x = area.min.x + size.x,
            Dock::Right => part.min.x = area.max.x - size.x,
            Dock::Top => part.max.y = area.min.y + size.y,
            Dock::Bottom => part.min.y = area.max.y - size.y,
        }
        part
    }
}

/// How the panel is shown.
#[derive(Clone, Copy, Debug)]
pub(super) struct Work {
    pub shown: bool,
    pub tab: Tab,
    /// Takes the place of the 3D view too.
    pub fills: bool,
    dock: Dock,
}

impl Work {
    /// The panel at the side where it was last.
    pub fn load(shown: bool) -> Self {
        let word = rescue::kept(KEPT_IN).and_then(|file| std::fs::read_to_string(file).ok());
        let dock = word.and_then(|word| Dock::from_word(word.trim()));
        Self {
            shown,
            tab: Tab::default(),
            fills: false,
            dock: dock.unwrap_or_default(),
        }
    }

    /// Move the panel to another side, and remember that for next time.
    fn move_to(&mut self, dock: Dock) {
        self.dock = dock;
        self.fills = false;
        // It's only a convenience, so it's no problem if this fails.
        if let Some(file) = rescue::kept(KEPT_IN) {
            if let Some(folder) = file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            let _ = std::fs::write(file, self.dock.word());
        }
    }

    /// The tabs, then whatever else a tab has at its top: on the same line if there's
    /// room, or else on the next. The buttons for the whole panel are at the end.
    pub fn bar<R>(&mut self, ui: &mut egui::Ui, more: impl FnOnce(&mut egui::Ui) -> R) -> R {
        if ui.available_width() >= NARROW {
            return ui
                .horizontal(|ui| {
                    self.tabs(ui);
                    ui.separator();
                    more(ui)
                })
                .inner;
        }
        ui.horizontal(|ui| self.tabs(ui));
        // Rust: this one wraps, so that nothing is cut off at the side.
        ui.horizontal_wrapped(more).inner
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        // First, so that the rest of the line leaves room for them.
        let area = ui.max_rect();
        let hint = "Close it. View > Work Panel brings it back.";
        if corner_button(ui, area, hint) {
            self.shown = false;
        }
        let size = egui::vec2(DOCK_BUTTON, ui.spacing().interact_size.y);
        let width = CORNER + 6.0 + size.x * Dock::ALL.len() as f32;
        for (i, dock) in Dock::ALL.into_iter().enumerate() {
            let left = area.right() - width + i as f32 * size.x;
            let button = egui::Rect::from_min_size(egui::pos2(left, area.top()), size);
            if self.dock_button(ui, button, dock) {
                self.move_to(dock);
            }
        }
        ui.set_max_width(area.width() - width - ui.spacing().item_spacing.x);
        for tab in Tab::ALL {
            ui.selectable_value(&mut self.tab, tab, tab.title());
        }
        ui.separator();
        let word = if self.fills { "Smaller" } else { "Larger" };
        let hint = "Fills the window, or brings back the 3D view";
        if ui.button(word).on_hover_text(hint).clicked() {
            self.fills = !self.fills;
        }
    }

    /// A small window with the part filled where the panel would go. Returns whether it
    /// was clicked.
    fn dock_button(self, ui: &mut egui::Ui, area: egui::Rect, dock: Dock) -> bool {
        let id = ui.scope_id().with(("dock", dock.word()));
        let button = ui.interact(area, id, egui::Sense::click());
        let is_here = self.dock == dock && !self.fills;
        let colour = match (is_here, button.hovered()) {
            (true, _) => ui.visuals().selection.stroke.color,
            (_, true) => egui::Color32::from_gray(200),
            _ => egui::Color32::from_gray(120),
        };
        let window = egui::Rect::from_center_size(area.center(), egui::vec2(15.0, 12.0));
        let painter = ui.painter();
        painter.rect_filled(dock.part_of(window, 0.4), 1.0, colour);
        let line = egui::Stroke::new(1.0, colour);
        painter.rect_stroke(window, 2.0, line, egui::StrokeKind::Inside);
        let what = format!("Work Panel at the {}", dock.word());
        button.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_here, &what));
        button.on_hover_text(&what).clicked()
    }
}

impl App {
    /// Bring a tab into view.
    pub(super) fn show_tab(&mut self, tab: Tab) {
        self.work.tab = tab;
        self.work.shown = true;
    }

    /// The panel at its side of the window. It keeps a size of its own for each side.
    pub(super) fn work_panel(&mut self, ui: &mut egui::Ui) {
        let dock = self.work.dock;
        let name = match dock {
            Dock::Left => "work left",
            Dock::Top => "work top",
            Dock::Bottom => "work bottom",
            Dock::Right => "work right",
        };
        let id = ui.scope_id().with_salt(egui::IdSalt::new(name));
        let area = ui.available_rect_before_wrap();
        let panel = match dock {
            Dock::Left => egui::Panel::left(name),
            Dock::Top => egui::Panel::top(name),
            Dock::Bottom => egui::Panel::bottom(name),
            Dock::Right => egui::Panel::right(name),
        };
        let (length, least, usual): (f32, f32, f32) = match dock.is_beside() {
            // Room for the tabs.
            true => (area.width(), 500.0, area.width() / 2.0),
            // Room for the search, the headings and a row or two.
            false => (area.height(), 100.0, 230.0),
        };
        let most = (length - LEAST_VIEW).max(100.0);
        panel
            .resizable(true)
            .default_size(usual)
            .size_range(least.min(most)..=most)
            .show(ui, |ui| {
                // Panels grow and shrink with what's in them. This one keeps the size it was
                // given, whatever is in there.
                let area = ui.available_rect_before_wrap();
                ui.allocate_rect(area, egui::Sense::hover());
                let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(area));
                inside.shrink_clip_rect(area);
                self.work_contents(&mut inside);
            });
        split_in_half(ui.ctx(), id, dock);
    }

    /// What's in the panel.
    pub(super) fn work_contents(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        match self.work.tab {
            Tab::Table if self.table.is_some() => self.table(ui),
            Tab::Graph if self.dataset.is_some() => self.graph(ui),
            tab => {
                self.work.bar(ui, |_| {});
                ui.add_space(4.0);
                if tab == Tab::Network && self.dataset.is_some() {
                    self.network_tab(ui);
                }
            }
        }
    }

    /// What's open, its details and the pins: side by side, or below each other if the
    /// panel is narrow.
    fn network_tab(&mut self, ui: &mut egui::Ui) {
        let titles = ["This network", "Details of each node", "Pins and notes"];
        if ui.available_width() < NARROW {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.strong(titles[0]);
                self.network_section(ui);
                ui.separator();
                ui.strong(titles[1]);
                self.columns_section(ui);
                ui.separator();
                ui.strong(titles[2]);
                self.pins_section(ui);
            });
            return;
        }
        ui.columns_const(|[about, details, pins]| {
            column(about, "about", titles[0], |ui| self.network_section(ui));
            column(details, "details", titles[1], |ui| self.columns_section(ui));
            column(pins, "pins", titles[2], |ui| self.pins_section(ui));
        });
    }

    /// Which version or moment is shown, as a way to where that's changed.
    pub(super) fn moment_status(&mut self, ui: &mut egui::Ui) {
        let versions = self.dataset.as_ref().and_then(|d| d.several_versions());
        let now = match (versions, &self.timeline) {
            (Some(v), _) => v.describe(),
            (_, Some(t)) => t.describe(),
            _ => return,
        };
        ui.weak("·");
        if ui
            .small_button(now)
            .on_hover_text("Show the 4th Axis box")
            .clicked()
        {
            self.boxes.add_fourth_axis();
            self.show_tab(Tab::Graph);
        }
    }
}

/// Double-clicking the panel's edge puts it halfway across the window.
fn split_in_half(ctx: &egui::Context, panel: egui::Id, dock: Dock) {
    // As egui names a panel's edge.
    let line = ctx.read_response(panel.with("__resize"));
    if line.is_some_and(|line| line.double_clicked())
        && let Some(mut state) = egui::PanelState::load(ctx, panel)
    {
        let middle = ctx.content_rect().center();
        match dock {
            Dock::Left => state.outer_rect.max.x = middle.x,
            Dock::Right => state.outer_rect.min.x = middle.x,
            Dock::Top => state.outer_rect.max.y = middle.y,
            Dock::Bottom => state.outer_rect.min.y = middle.y,
        }
        ctx.data_mut(|data| data.insert_persisted(panel, state));
        ctx.request_repaint();
    }
}

/// One of the columns of a tab, which scrolls by itself.
fn column(ui: &mut egui::Ui, id: &str, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    ui.label(egui::RichText::new(title).strong());
    egui::ScrollArea::both()
        .id_salt(id)
        .auto_shrink(false)
        .show(ui, content);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_are_remembered_by_name() {
        for dock in Dock::ALL {
            assert_eq!(Dock::from_word(dock.word()), Some(dock));
        }
        assert_eq!(Dock::from_word("middle"), None);
    }

    #[test]
    fn each_side_has_its_part() {
        let all = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 50.0));
        let part = |dock: Dock| dock.part_of(all, 0.4);
        assert_eq!(part(Dock::Left).right(), 40.0);
        assert_eq!(part(Dock::Right).left(), 60.0);
        assert_eq!(part(Dock::Top).bottom(), 20.0);
        assert_eq!(part(Dock::Bottom).top(), 30.0);
    }
}
