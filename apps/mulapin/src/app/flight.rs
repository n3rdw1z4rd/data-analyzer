//! Flying through the network. The pointer is captured then: moving it looks around, and
//! what's in the middle of the view is what a click selects.

use std::collections::HashSet;

use eframe::egui::{self, CursorGrab, Event, Key, PointerButton, RawInput, ViewportCommand};
use glam::{Vec2, Vec3};

use super::App;
use crate::dataset::Dataset;

/// The keys that move, and which way: to the right, up and forward. Up is always the
/// network's own up, however the view is tilted.
const KEYS: [(Key, Vec3); 6] = [
    (Key::W, Vec3::Z),
    (Key::S, Vec3::NEG_Z),
    (Key::D, Vec3::X),
    (Key::A, Vec3::NEG_X),
    (Key::E, Vec3::Y),
    (Key::Q, Vec3::NEG_Y),
];
/// How many times as fast it goes with Shift.
const FAST: f32 = 4.0;
/// How quickly it reaches its speed, and stops: higher is more sudden.
const GRIP: f32 = 8.0;
/// Speeds per second and distances, as parts of the network's radius.
const SLOWEST: f32 = 0.04;
const FASTEST: f32 = 3.0;
const LEAST_DEPTH: f32 = 0.3;
/// Look for the closest node again after going this part of the way to it.
const LOOK_AGAIN: f32 = 0.2;
/// Nodes up to this far from the middle of the view count as ahead, for each unit of depth.
const AHEAD: f32 = 0.12;

/// What goes on while flying.
#[derive(Default)]
pub(super) struct Flight {
    /// The keys that are down.
    held: HashSet<Key>,
    is_fast: bool,
    /// How far the mouse moved since the last frame.
    turned: Vec2,
    /// A click that wasn't dealt with yet, and whether it adds to the selection.
    click: Option<bool>,
    wants_fit: bool,
    is_over: bool,
    /// The panels were told that the pointer is gone.
    has_taken_pointer: bool,
    /// Where the pointer goes back to.
    pointer: Option<egui::Pos2>,
    velocity: Vec3,
    /// The distance to the closest node, and where that was measured.
    closest: Option<(f32, Vec3)>,
}

impl Flight {
    /// Take the input that's for flying, before menus and panels get to see it.
    fn take(&mut self, input: &mut RawInput) {
        // Somebody went to another app.
        self.is_over |= !input.focused;
        input.events.retain(|event| match event {
            Event::ModifiersChanged(modifiers) => {
                self.is_fast = modifiers.shift;
                true
            }
            Event::MouseMoved(by) => {
                self.turned += Vec2::new(by.x, by.y);
                false
            }
            Event::PointerButton {
                button,
                pressed,
                modifiers,
                ..
            } => {
                if *button == PointerButton::Primary && *pressed {
                    self.click = Some(modifiers.command);
                }
                false
            }
            Event::Key {
                key,
                physical_key,
                pressed,
                modifiers,
                ..
            } => {
                // By their place, so that they're together on any keyboard.
                let place = physical_key.unwrap_or(*key);
                if !pressed {
                    self.held.remove(&place);
                    // It may have gone down before.
                    return true;
                }
                if modifiers.command {
                    // A shortcut, which may well need the pointer.
                    self.is_over = true;
                    return true;
                }
                self.held.insert(place);
                self.is_over |= *key == Key::Escape;
                self.wants_fit |= *key == Key::F;
                false
            }
            Event::PointerMoved(_)
            | Event::MouseWheel { .. }
            | Event::Zoom(_)
            | Event::Touch { .. }
            | Event::Text(_)
            | Event::Ime(_) => false,
            _ => true,
        });
        if !std::mem::replace(&mut self.has_taken_pointer, true) {
            input.events.push(Event::PointerGone);
        }
    }

    /// Which way the keys say to go: to the right, up and forward.
    fn way(&self) -> Vec3 {
        let held = KEYS.iter().filter(|(key, _)| self.held.contains(key));
        held.map(|(_, way)| *way).sum::<Vec3>().normalize_or_zero()
    }

    /// The distance to the closest node, which decides how fast to go.
    fn closest(&mut self, d: &Dataset, eye: Vec3) -> f32 {
        if let Some((distance, from)) = self.closest
            && from.distance(eye) < distance * LOOK_AGAIN
        {
            return distance;
        }
        let distances = d.shown_places().map(|p| p.distance_squared(eye));
        let closest = distances.reduce(f32::min).map_or(d.radius, f32::sqrt);
        self.closest = Some((closest, eye));
        closest
    }
}

/// How far ahead the first node is, right in the middle of the view or close to it.
fn depth_ahead(places: impl Iterator<Item = Vec3>, eye: Vec3, forward: Vec3) -> Option<f32> {
    let depths = places.filter_map(|p| {
        let to = p - eye;
        let depth = to.dot(forward);
        let aside = (to - forward * depth).length();
        (depth > 0.0 && aside <= depth * AHEAD).then_some(depth)
    });
    depths.reduce(f32::min)
}

impl App {
    pub(super) fn is_flying(&self) -> bool {
        self.flight.is_some()
    }

    /// Capture the pointer and start flying from where the eye is.
    pub(super) fn take_off(&mut self, ctx: &egui::Context) {
        if self.is_flying() {
            return;
        }
        self.work.fills = false;
        self.turning = false;
        (self.turn, self.glide, self.area) = (None, None, None);
        self.following = false;
        self.look_later = false;
        self.flight = Some(Flight {
            pointer: ctx.input(|i| i.pointer.latest_pos()),
            ..Flight::default()
        });
        // A Mac can only lock it in place, and X11 only keep it inside the window. Where
        // both work, the last one counts. What doesn't work changes nothing.
        for grab in [CursorGrab::Confined, CursorGrab::Locked] {
            ctx.send_viewport_cmd(ViewportCommand::CursorGrab(grab));
        }
        ctx.send_viewport_cmd(ViewportCommand::CursorVisible(false));
        ctx.request_repaint();
    }

    /// Give the pointer back, and orbit what's ahead from here on. The view stays as it is.
    pub(super) fn land(&mut self, ctx: &egui::Context) {
        let Some(flight) = self.flight.take() else {
            return;
        };
        ctx.send_viewport_cmd(ViewportCommand::CursorGrab(CursorGrab::None));
        if let Some(at) = flight.pointer {
            ctx.send_viewport_cmd(ViewportCommand::CursorPosition(at));
        }
        ctx.send_viewport_cmd(ViewportCommand::CursorVisible(true));
        self.glide = None;
        self.following = false;
        self.holds_still = true;
        let Some(d) = &self.dataset else { return };
        let (eye, forward) = (self.camera.eye(), self.camera.forward());
        let pointed = self.hovered.map(|n| (d.place(n) - eye).dot(forward));
        let center = (d.center - eye).dot(forward);
        let depth = pointed
            .filter(|depth| *depth > 0.0)
            .or_else(|| depth_ahead(d.shown_places(), eye, forward))
            .or(Some(center).filter(|depth| *depth > 0.0));
        if let Some(depth) = depth {
            self.camera.reach_to(depth);
        }
    }

    /// The same, if there's a flight, but with the pointer here instead of where it was.
    pub(super) fn land_at(&mut self, ctx: &egui::Context, at: egui::Pos2) {
        if let Some(flight) = &mut self.flight {
            flight.pointer = Some(at);
            self.land(ctx);
        }
    }

    /// Take what's meant for flying out of the input.
    pub(super) fn take_flight_input(&mut self, input: &mut RawInput) {
        if let Some(flight) = &mut self.flight {
            flight.take(input);
        }
    }

    /// Fly on for `dt` seconds.
    pub(super) fn step_flight(&mut self, ctx: &egui::Context, dt: f32) {
        let Some(flight) = &mut self.flight else {
            return;
        };
        let Some(d) = self.dataset.as_ref().filter(|_| !flight.is_over) else {
            self.land(ctx);
            return;
        };
        let turned = std::mem::take(&mut flight.turned);
        let way = flight.way();
        if way != Vec3::ZERO {
            self.glide = None;
        }
        if self.glide.is_some() {
            // On the way to what F shows, it looks around that.
            self.camera.orbit(turned);
        } else {
            self.following = false;
            self.camera.look(turned);
            let radius = d.radius.max(1.0);
            let closest = flight.closest(d, self.camera.eye());
            let speed = closest.clamp(radius * SLOWEST, radius * FASTEST);
            let speed = speed * if flight.is_fast { FAST } else { 1.0 };
            let ahead = self.camera.forward() * way.z + self.camera.right() * way.x;
            let goal = (ahead + Vec3::Y * way.y).normalize_or_zero() * speed;
            let part = 1.0 - (-GRIP * dt).exp();
            flight.velocity += (goal - flight.velocity) * part;
            if way == Vec3::ZERO && flight.velocity.length() < radius * 1e-4 {
                flight.velocity = Vec3::ZERO;
            }
            self.camera.focus += flight.velocity * dt;
            // It decides how far away links fade, and how close something can be drawn.
            let depth = closest.max(radius * LEAST_DEPTH);
            let now = self.camera.distance;
            if (depth / now - 1.0).abs() > 1e-3 {
                self.camera.reach_to(now * (depth / now).powf(part));
            }
        }
        if std::mem::take(&mut flight.wants_fit) {
            flight.velocity = Vec3::ZERO;
            self.fit();
        }
        ctx.request_repaint();
    }

    /// The click since the last frame, and whether it adds to the selection.
    pub(super) fn flight_click(&mut self) -> Option<bool> {
        self.flight.as_mut()?.click.take()
    }

    /// Mark the middle of the view, and name the node there.
    pub(super) fn draw_aim(&self, painter: &egui::Painter, view: egui::Rect) {
        let at = view.center();
        let (dark, light) = (egui::Color32::BLACK, egui::Color32::WHITE);
        // Dark around it, to be seen on any color.
        for (radius, color) in [(3.0, dark), (2.0, light)] {
            painter.circle_filled(at, radius, color);
        }
        let name = self.hovered.zip(self.dataset.as_ref());
        if let Some((node, d)) = name {
            let name: String = d.network.names[node as usize].chars().take(60).collect();
            let font = egui::FontId::monospace(13.0);
            let text = painter.layout_no_wrap(name, font, light);
            let corner = at + egui::vec2(-text.size().x / 2.0, 22.0);
            let area = egui::Rect::from_min_size(corner, text.size()).expand(4.0);
            painter.rect_filled(area, 3.0, dark.gamma_multiply(0.75));
            painter.galley(corner, text, light);
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Modifiers;

    use super::*;

    fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn take(flight: &mut Flight, events: Vec<Event>) -> Vec<Event> {
        let mut input = RawInput {
            events,
            ..RawInput::default()
        };
        flight.take(&mut input);
        input.events
    }

    #[test]
    fn panels_see_nothing_of_a_flight() {
        let mut flight = Flight::default();
        let none = Modifiers::NONE;
        let events = vec![
            key(Key::W, true, none),
            Event::Text("w".into()),
            Event::PointerMoved(egui::pos2(5.0, 5.0)),
            Event::MouseMoved(egui::vec2(3.0, 1.0)),
            Event::MouseMoved(egui::vec2(3.0, 1.0)),
        ];
        assert_eq!(take(&mut flight, events), [Event::PointerGone]);
        assert_eq!(flight.turned, Vec2::new(6.0, 2.0));
        assert_eq!(flight.way(), Vec3::Z);
        // Both ways at once is neither.
        assert_eq!(take(&mut flight, vec![key(Key::S, true, none)]), []);
        assert_eq!(flight.way(), Vec3::ZERO);
        take(&mut flight, vec![key(Key::W, false, none)]);
        assert_eq!(flight.way(), Vec3::NEG_Z);
        assert!(!flight.is_over);
    }

    #[test]
    fn esc_shortcuts_and_other_apps_end_it() {
        let mut flight = Flight::default();
        // Or it would also clear the selection.
        let left = take(&mut flight, vec![key(Key::Escape, true, Modifiers::NONE)]);
        assert!(flight.is_over && left == [Event::PointerGone]);

        let mut flight = Flight::default();
        let save = key(Key::S, true, Modifiers::COMMAND);
        let left = take(&mut flight, vec![save.clone()]);
        assert!(flight.is_over && left == [save, Event::PointerGone]);

        let mut flight = Flight::default();
        let mut input = RawInput {
            focused: false,
            ..RawInput::default()
        };
        flight.take(&mut input);
        assert!(flight.is_over);
    }

    #[test]
    fn finds_what_is_ahead() {
        let places = [
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::new(8.0, 0.0, -9.0),
            Vec3::new(1.0, 0.0, -20.0),
            Vec3::new(0.0, 0.0, -50.0),
        ];
        let ahead = |forward| depth_ahead(places.into_iter(), Vec3::ZERO, forward);
        assert_eq!(ahead(Vec3::NEG_Z), Some(20.0));
        assert_eq!(ahead(Vec3::Y), None);
    }
}
