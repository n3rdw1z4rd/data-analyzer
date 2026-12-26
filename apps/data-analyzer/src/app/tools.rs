//! The panel on the left, which shows one tool at a time.

use eframe::egui;

use super::App;
use crate::dataset::Dataset;

/// What the panel on the left can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Files,
    Communities,
    KeyNodes,
    Odd,
    Dependencies,
    Axes,
    Drawing,
    Sample,
    Speed,
    Controls,
}

impl Tool {
    /// All of them, in the order they're listed.
    pub const ALL: [Tool; 10] = [
        Tool::Files,
        Tool::Communities,
        Tool::KeyNodes,
        Tool::Odd,
        Tool::Dependencies,
        Tool::Axes,
        Tool::Drawing,
        Tool::Sample,
        Tool::Speed,
        Tool::Controls,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Tool::Files => "Files and Folders",
            Tool::Communities => "Communities",
            Tool::KeyNodes => "Key Nodes",
            Tool::Odd => "Odd Ones Out",
            Tool::Dependencies => "Dependencies",
            Tool::Axes => "Axes and Time",
            Tool::Drawing => "Drawing Options",
            Tool::Sample => "Generate a Sample",
            Tool::Speed => "Drawing Speed",
            Tool::Controls => "Mouse and Keys",
        }
    }

    /// Whether there's anything in it for a network, or why not.
    pub fn suits(self, d: &Dataset) -> Result<(), &'static str> {
        match self {
            Tool::Files if d.files.is_none() => Err("Only for a repository or folder"),
            _ => Ok(()),
        }
    }
}

impl App {
    /// Open the panel on the left with this tool.
    pub(super) fn show_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.show_tools = true;
    }

    /// Choose a tool that suits the network that was just opened.
    pub(super) fn settle_tool(&mut self) {
        let Some(d) = &self.dataset else { return };
        if d.files.is_some() {
            self.show_tool(Tool::Files);
        } else if self.tool.suits(d).is_err() {
            self.tool = Tool::Communities;
            self.show_tools = false;
        }
    }

    /// The name of the tool, which is also a list to choose another from.
    pub(super) fn tool_header(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let title = egui::RichText::new(self.tool.title()).heading();
            egui::ComboBox::from_id_salt("tool")
                .selected_text(title)
                .width(ui.available_width() - 40.0)
                .height(400.0)
                .show_ui(ui, |ui| {
                    for tool in Tool::ALL {
                        let can = self.dataset.as_ref().map_or(Ok(()), |d| tool.suits(d));
                        ui.add_enabled_ui(can.is_ok(), |ui| {
                            ui.selectable_value(&mut self.tool, tool, tool.title())
                                .on_disabled_hover_text(can.err().unwrap_or_default());
                        });
                    }
                });
            if ui.button("×").on_hover_text("Close this panel").clicked() {
                self.show_tools = false;
            }
        });
        ui.separator();
    }

    /// What's in the tool that's showing.
    pub(super) fn tool_contents(&mut self, ui: &mut egui::Ui) {
        match self.tool {
            Tool::Files => self.files_section(ui),
            Tool::Communities => self.communities_section(ui),
            Tool::KeyNodes => self.keys_section(ui),
            Tool::Odd => self.odd_section(ui),
            Tool::Dependencies => self.layers_section(ui),
            Tool::Axes => {
                ui.add_enabled_ui(!self.busy(), |ui| self.axes_section(ui));
            }
            Tool::Drawing => self.view_section(ui),
            Tool::Sample => self.sample_section(ui),
            Tool::Speed => self.speed_section(ui),
            Tool::Controls => controls(ui),
        }
    }
}

/// How to move around.
fn controls(ui: &mut egui::Ui) {
    let lines = [
        ("Drag", "orbit"),
        ("Right-drag or Shift-drag", "pan"),
        ("Scroll or pinch", "zoom"),
        ("Click a node or its name", "select it"),
        ("F", "fit the selection, or everything"),
        ("Esc", "clear the selection"),
        ("Left and right arrow", "go to another version"),
        (
            "Shift-click on the timeline",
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
