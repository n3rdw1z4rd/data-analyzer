//! Small windows over the rest: settings, making up a sample, and help.

use eframe::egui;

use super::App;

/// A small window that can be open. There's one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Window {
    Settings,
    Sample,
    Controls,
}

impl Window {
    #[cfg(test)]
    pub const ALL: [Window; 3] = [Window::Settings, Window::Sample, Window::Controls];

    pub fn title(self) -> &'static str {
        match self {
            Window::Settings => "Settings",
            Window::Sample => "Generate a Random Network",
            Window::Controls => "Mouse and Keys",
        }
    }
}

impl App {
    /// Whether the files and folders on the left are showing.
    pub(super) fn shows_files(&self) -> bool {
        self.show_files && self.dataset.as_ref().is_some_and(|d| d.files.is_some())
    }

    /// The window that's open, if any.
    pub(super) fn open_window(&mut self, ctx: &egui::Context) {
        let Some(window) = self.window else { return };
        let mut is_open = true;
        egui::Window::new(window.title())
            .open(&mut is_open)
            .collapsible(false)
            .resizable(false)
            .default_width(320.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| match window {
                Window::Settings => {
                    ui.strong("Drawing");
                    self.view_section(ui);
                    ui.separator();
                    ui.strong("Drawing speed");
                    self.speed_section(ui);
                }
                Window::Sample => self.sample_section(ui),
                Window::Controls => controls(ui),
            });
        if !is_open {
            self.window = None;
        }
    }
}

/// How to move around and select.
fn controls(ui: &mut egui::Ui) {
    let command = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    let lines = [
        ("Drag".into(), "orbit"),
        ("Right-drag or Shift-drag".into(), "pan"),
        ("Scroll or pinch".into(), "zoom"),
        ("Click a node or its name".into(), "select it"),
        (
            format!("{command}-click"),
            "add to the selection, or take out",
        ),
        (format!("{command}-drag"), "add all nodes in a box"),
        (
            "Shift-click in the table".into(),
            "select every row up to there",
        ),
        ("F".into(), "fit the selection, or everything"),
        ("Esc".into(), "clear the selection"),
        ("Left and right arrow".into(), "go to another version"),
        (
            "Shift-click on the timeline".into(),
            "choose which to compare with",
        ),
    ];
    for (keys, does) in lines {
        ui.label(egui::RichText::new(keys).strong());
        ui.weak(format!("  {does}"));
    }
    ui.add_space(6.0);
    ui.weak("Other shortcuts are in the menus.");
}
