//! What sets one app apart from the others that are built on this library.

use std::any::Any;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use da_core::{History, Network, Repository};
use eframe::egui;

use crate::app::App;

/// What an app is called, and what it can open. The menus and tools follow from it.
pub struct About {
    /// Its name, which is also the program's.
    pub name: &'static str,
    /// What it does, in a few words.
    pub summary: &'static str,
    /// Whether it's for tables of data. It then opens them, makes up samples, and
    /// has the globe, the axes and links by your own rule.
    pub tables: bool,
    /// How it reads folders of code, if it does.
    pub code: Option<Code>,
}

/// How a network looked when it was saved, by the names of the choices.
pub type View = BTreeMap<String, String>;

/// How an app reads folders of code. These run in the background, so they're plain
/// functions that know nothing of the window.
#[derive(Clone, Copy)]
pub struct Code {
    /// Read a folder.
    pub read: fn(&Path) -> Result<Opened, String>,
    /// Get a saved repository ready to show, with its network and how it looked.
    pub restore: fn(Repository, &Network, &View) -> Box<dyn Extra>,
}

/// A folder of code that was read.
pub struct Opened {
    /// Its files over time.
    pub history: History,
    /// What else is known about them.
    pub extra: Box<dyn Extra>,
    /// What someone should know about how it was read.
    pub notes: Vec<String>,
}

/// What only one app knows about an open network.
// Rust: `Any` lets that app get its own type back, and `Send` lets a background
// thread make it.
pub trait Extra: Any + Send {
    /// Another version is shown now, in which these nodes don't exist.
    fn version_shown(&mut self, absent: &[bool]);

    /// Whether links go from one end to the other, rather than just between them.
    fn has_direction(&self) -> bool;

    /// The part to save in project files.
    fn repository(&self) -> &Arc<Repository>;

    /// Write down how it looks, for project files.
    fn save(&self, put: &mut dyn FnMut(&str, String));
}

/// An app: what it is, and what it adds to the window.
pub trait Product {
    /// What it's called and can open.
    fn about(&self) -> &'static About;

    /// Another network was opened. Forget what was known about the last.
    fn opened(&mut self) {}

    /// Its own choices in the bar at the top.
    fn bar(&mut self, _app: &mut App, _ui: &mut egui::Ui) {}

    /// Its own tool, on the left.
    fn tool(&mut self, _app: &mut App, _ui: &mut egui::Ui) {}

    /// More about the selected node. Returns whether that covers its links, which
    /// are listed otherwise.
    fn selection(&mut self, _app: &mut App, _ui: &mut egui::Ui, _node: u32) -> bool {
        false
    }

    /// Draw over the 3D view, below the names of nodes. Returns the areas that
    /// names should keep clear of.
    fn draw(&self, _app: &App, _painter: &egui::Painter, _view: egui::Rect) -> Vec<egui::Rect> {
        Vec::new()
    }
}
