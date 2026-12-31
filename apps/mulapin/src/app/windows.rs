//! Small windows over the rest: settings, making up a sample, and help.

use eframe::egui;

use super::App;
use super::menu::GUIDE;

/// Where the source code is.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// A small window that can be open. There's one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Window {
    Settings,
    Sample,
    Controls,
    About,
}

impl Window {
    #[cfg(test)]
    pub const ALL: [Window; 4] = [
        Window::Settings,
        Window::Sample,
        Window::Controls,
        Window::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Window::Settings => "Settings",
            Window::Sample => "Generate Sample Data",
            Window::Controls => "Mouse and Keys",
            Window::About => "About mul.apin",
        }
    }
}

impl App {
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
                Window::About => about(ui),
            });
        if !is_open {
            self.window = None;
        }
    }
}

/// What this is, and where to find more.
fn about(ui: &mut egui::Ui) {
    ui.strong("mul.apin");
    ui.add_space(6.0);
    ui.label(
        "Finds what isn't obvious in large networks: clusters, odd links, dependencies and change.",
    );
    ui.add_space(6.0);
    ui.label(
        "Named after MUL.APIN, a Babylonian catalog of stars and constellations from about 3,000 \
         years ago: people looked at scattered points, and saw how they belong together.",
    );
    ui.add_space(6.0);
    ui.hyperlink_to("Source code on GitHub", REPOSITORY);
    ui.hyperlink_to("Guide on the web", GUIDE);
    ui.hyperlink_to(
        "Report a problem",
        concat!(env!("CARGO_PKG_REPOSITORY"), "/issues"),
    );
    ui.add_space(6.0);
    ui.weak("Free software under the AGPL 3.0 license");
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
        ("Shift-scroll".into(), "stretch everything out, or an axis"),
        ("Click a node or its name".into(), "select it"),
        (
            format!("{command}-click"),
            "add to the selection, or take out",
        ),
        (
            format!("{command}-drag"),
            "add nodes by dragging around them",
        ),
        (
            "Shift-click in the table".into(),
            "select every row up to there",
        ),
        ("F".into(), "fit the selection, or everything"),
        ("Shift+F".into(), "fly, until Esc"),
        ("Esc".into(), "clear the selection"),
        ("Left and right arrow".into(), "go to another version"),
        (
            "Shift-click on the bars".into(),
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
