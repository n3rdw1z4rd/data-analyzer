//! Pinning nodes and links, writing notes, and not losing them.

use eframe::egui;

use super::{App, panel};
use crate::dataset::Source;
use crate::pins::Spot;
use crate::rescue;

/// The colour of pins, in the 3D view and beside notes.
pub(super) const GOLD: egui::Color32 = egui::Color32::from_rgb(0xff, 0xd7, 0x4a);

/// What to do once unsaved pins are dealt with.
pub(super) enum Leaving {
    /// Show another network.
    Open(Source),
    /// Close the app.
    Quit,
}

impl App {
    /// The list of pins, with a click to go to one.
    pub(super) fn pins_section(&mut self, ui: &mut egui::Ui) {
        let chosen = self.chosen();
        let Some(d) = &mut self.dataset else { return };
        let mut undo = false;
        if let Some(pin) = d.pins.removed() {
            let title = pin.spot.title(&d.network, d.folders());
            ui.weak(format!("Unpinned {title}"));
            undo = ui.button("Undo").clicked();
        }
        if undo {
            d.pins.undo();
        }
        if d.pins.list().is_empty() {
            ui.weak("Select a node and press Pin to keep it here, with a note.");
            return;
        }
        let mut go_to = None;
        panel::tall_list(ui, "pins", |ui| {
            for pin in d.pins.list() {
                let is_selected = chosen == Some(pin.spot);
                let title = pin.spot.title(&d.network, d.folders());
                let line = ui.selectable_label(is_selected, title);
                if line.on_hover_text(&pin.note).clicked() {
                    go_to = Some(pin.spot);
                }
                if !pin.spot.is_there(&d.network) {
                    ui.weak("  Not linked now");
                }
                if let Some(first) = pin.note.lines().find(|l| !l.trim().is_empty()) {
                    ui.weak(format!("  {}", first.trim()));
                }
            }
        });
        let hint = "Copies all pins and notes as text, to paste in a document";
        if ui.button("Copy all").on_hover_text(hint).clicked() {
            ui.ctx()
                .copy_text(d.pins.as_text(&d.network, d.folders(), &d.title));
        }
        if let Some(spot) = go_to {
            self.go_to_spot(spot);
        }
    }

    /// Pin a node or folder, unless it is already.
    pub(super) fn pin(&mut self, what: Spot) {
        let Some(d) = &mut self.dataset else { return };
        // Why it stands out is a good start for a note.
        let odd = d.oddities.as_ref().filter(|o| !o.outdated);
        let why = odd.and_then(|o| match what {
            Spot::Node(node) => o.about(&d.network, node),
            _ => None,
        });
        d.pins.add(what, why.unwrap_or_default());
    }

    /// Notes for what's selected, and for the links of a node, with a way to unpin
    /// them.
    pub(super) fn pins_on(&mut self, ui: &mut egui::Ui, what: Spot) {
        let Some(d) = &mut self.dataset else { return };
        let spots: Vec<Spot> = d.pins.list().iter().map(|p| p.spot).collect();
        for spot in spots.into_iter().filter(|&s| match what {
            Spot::Node(node) => s.touches(node),
            _ => s == what,
        }) {
            let title = match spot {
                Spot::Node(_) | Spot::Folder(_) => "Pinned".to_string(),
                Spot::Link([a, b]) => {
                    let other = if what == Spot::Node(a) { b } else { a };
                    format!("Pinned link to {}", d.network.names[other as usize])
                }
            };
            let mut unpin = false;
            ui.horizontal(|ui| {
                ui.colored_label(GOLD, title);
                unpin = ui.small_button("Unpin").clicked();
            });
            let mut note = d.pins.on(spot).map_or(String::new(), |p| p.note.clone());
            let editor = egui::TextEdit::multiline(&mut note)
                // Its own, so that the cursor doesn't move on to another's note.
                .id_salt(match spot {
                    Spot::Node(n) => ("note", n, n),
                    Spot::Link([a, b]) => ("note", a, b),
                    Spot::Folder(f) => ("folder note", f as u32, 0),
                })
                .hint_text("Why does this matter?")
                .desired_rows(3)
                .desired_width(270.0);
            if ui.add(editor).changed() {
                d.pins.write(spot, note);
            }
            if unpin {
                d.pins.remove(spot);
            }
        }
    }

    /// Mark pins in the 3D view: rings around nodes, and lines for links.
    pub(super) fn draw_pins(&self, painter: &egui::Painter, rect: egui::Rect) {
        let Some(d) = &self.dataset else { return };
        let size = glam::Vec2::new(rect.width(), rect.height());
        let is_shown = |n: u32| d.is_shown(n) && self.timeline.as_ref().is_none_or(|t| t.shows(n));
        // Where a node is on screen, and its radius there.
        let place = |n: u32| {
            let (at, scale) = self.camera.to_screen(d.place(n), size)?;
            let radius = d.radii[n as usize] * self.settings.node_scale * scale;
            is_shown(n).then_some((rect.min + egui::vec2(at.x, at.y), radius))
        };
        let stroke = egui::Stroke::new(2.0, GOLD);
        for pin in d.pins.list() {
            match pin.spot {
                Spot::Node(n) => {
                    if let Some((at, radius)) = place(n) {
                        painter.circle_stroke(at, radius.max(4.0) + 3.0, stroke);
                    }
                }
                Spot::Link([a, b]) if pin.spot.is_there(&d.network) => {
                    if let (Some((a, _)), Some((b, _))) = (place(a), place(b)) {
                        painter.line_segment([a, b], stroke);
                    }
                }
                Spot::Link(_) => {}
                Spot::Folder(folder) => {
                    if let Some((centre, radius)) = self.ring(folder, rect) {
                        painter.circle_stroke(centre, radius + 2.0, stroke);
                    }
                }
            }
        }
    }

    /// Whether there are pins that would be lost.
    fn has_unsaved_pins(&self) -> bool {
        self.dataset.as_ref().is_some_and(|d| d.pins.is_unsaved())
    }

    /// Show another network, after asking about unsaved pins.
    pub(super) fn load(&mut self, ctx: &egui::Context, source: Source) {
        if self.has_unsaved_pins() {
            self.leaving = Some(Leaving::Open(source));
        } else {
            self.start_loading(ctx, source);
        }
    }

    /// Don't let the window close on unsaved pins.
    pub(super) fn guard_closing(&mut self, ctx: &egui::Context) {
        let is_closing = ctx.input(|i| i.viewport().close_requested());
        if is_closing && self.has_unsaved_pins() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.leaving = Some(Leaving::Quit);
        }
    }

    /// Carry on with what was held up, now that the pins are dealt with.
    pub(super) fn leave(&mut self, ctx: &egui::Context) {
        if self.has_unsaved_pins() {
            return;
        }
        match self.leaving.take() {
            Some(Leaving::Open(source)) => self.start_loading(ctx, source),
            Some(Leaving::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
    }

    /// Ask what to do about unsaved pins.
    pub(super) fn ask_to_save(&mut self, ctx: &egui::Context) {
        if self.leaving.is_none() || self.saving.is_some() {
            return;
        }
        let (mut save, mut drop, mut cancel) = (false, false, false);
        let question = egui::Modal::new(egui::Id::unique("unsaved pins")).show(ctx, |ui| {
            ui.heading("Save your pins and notes?");
            ui.label("Some haven't been saved yet, and would be lost.");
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
            if let Some(d) = &mut self.dataset {
                d.pins.saved(d.pins.edits());
                if d.rescued {
                    d.rescued = false;
                    rescue::discard();
                }
            }
            self.leave(ctx);
        } else if cancel || question.should_close() {
            self.leaving = None;
        }
    }

    /// Offer what was put aside last time.
    pub(super) fn offer_rescued(&mut self, ctx: &egui::Context) {
        if !self.offering || self.loading.is_some() {
            return;
        }
        let (mut open, mut drop) = (false, false);
        egui::Modal::new(egui::Id::unique("rescued pins")).show(ctx, |ui| {
            ui.heading("Get back your pins and notes?");
            ui.label("The app was closed last time before they were saved.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                open = ui.button("Open them").clicked();
                drop = ui.button("Throw away").clicked();
            });
        });
        if open || drop {
            self.offering = false;
        }
        if drop {
            rescue::discard();
        }
        if let Some(file) = rescue::file().filter(|_| open) {
            self.start_loading(ctx, Source::Rescued(file));
        }
    }

    /// Put unsaved pins aside. This is the last chance, with no way to ask.
    pub(super) fn rescue_pins(&self) {
        let Some(d) = self.dataset.as_ref().filter(|d| d.pins.is_unsaved()) else {
            return;
        };
        let Some(file) = rescue::file() else {
            eprintln!("can't keep unsaved pins: no folder for them");
            return;
        };
        let mut view = self.view_to_save();
        rescue::describe(&mut view, &d.title, d.saved_at.as_deref());
        let history = d.versions.as_ref().map(|v| &*v.history);
        let repository = d.files.as_ref().map(|f| &*f.repository);
        let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
        let result = folder.map_err(|e| e.to_string()).and_then(|()| {
            let places = &d.places;
            da_io::project::save(&file, &d.network, places, &view, history, repository)
        });
        if let Err(e) = result {
            eprintln!("can't keep unsaved pins in {}: {e}", file.display());
        }
    }
}
