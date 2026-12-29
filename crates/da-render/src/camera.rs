//! A camera that orbits a focus point.

use glam::{EulerRot, Mat4, Quat, Vec2, Vec3, Vec4};

/// Radians per point of mouse travel.
const ORBIT_SPEED: f32 = 0.005;
/// The same for looking around.
const LOOK_SPEED: f32 = 0.0025;
/// The distance to the focus stays between these.
const CLOSEST: f32 = 0.01;
const FARTHEST: f32 = 1.0e7;
/// Pitch stops just short of straight up or down.
const MAX_PITCH: f32 = 1.54;
/// Vertical field of view, in radians.
const FOV_Y: f32 = 0.8;
/// How quickly a glide closes in: after 1 / this many seconds, about a third of
/// the way is left.
const GLIDE_SPEED: f32 = 9.0;

/// Where the view is seen from: a distance and direction from a focus point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    /// The point it orbits.
    pub focus: Vec3,
    /// Radians; 0 looks toward −z.
    pub yaw: f32,
    /// Radians, up positive.
    pub pitch: f32,
    /// How far the eye is from the focus.
    pub distance: f32,
    /// Where the focus appears from side to side: 0 is the middle of the view, 1 its right
    /// edge. The view still turns around the focus.
    pub aside: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            focus: Vec3::ZERO,
            yaw: 0.6,
            pitch: -0.35,
            distance: 300.0,
            aside: 0.0,
        }
    }
}

impl OrbitCamera {
    /// Which way the camera is turned. It looks along its own −z.
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }

    /// Where the camera is.
    pub fn eye(&self) -> Vec3 {
        self.focus + self.rotation() * Vec3::Z * self.distance
    }

    /// Turn around the focus by a pointer movement, in points.
    pub fn orbit(&mut self, delta: Vec2) {
        self.yaw -= delta.x * ORBIT_SPEED;
        self.pitch = (self.pitch - delta.y * ORBIT_SPEED).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// The way it looks.
    pub fn forward(&self) -> Vec3 {
        self.rotation() * Vec3::NEG_Z
    }

    /// The way to the right of the view.
    pub fn right(&self) -> Vec3 {
        self.rotation() * Vec3::X
    }

    /// Look around from where the eye is, by a mouse movement.
    pub fn look(&mut self, delta: Vec2) {
        let eye = self.eye();
        self.orbit(delta * LOOK_SPEED / ORBIT_SPEED);
        self.focus = eye + self.forward() * self.distance;
    }

    /// Orbit a point this far ahead, without moving the eye.
    pub fn reach_to(&mut self, distance: f32) {
        let eye = self.eye();
        self.distance = distance.clamp(CLOSEST, FARTHEST);
        self.focus = eye + self.forward() * self.distance;
    }

    /// Drag the network with the pointer. `view_height` is in the same units as
    /// `delta`, so what's at the focus stays under the pointer.
    pub fn pan(&mut self, delta: Vec2, view_height: f32) {
        let per_point = 2.0 * self.distance * (FOV_Y / 2.0).tan() / view_height.max(1.0);
        let r = self.rotation();
        self.focus += (r * Vec3::NEG_X * delta.x + r * Vec3::Y * delta.y) * per_point;
    }

    /// Move closer (`factor` above 1) or farther away.
    pub fn zoom(&mut self, factor: f32) {
        if factor.is_finite() && factor > 0.0 {
            self.distance = (self.distance / factor).clamp(CLOSEST, FARTHEST);
        }
    }

    /// Show all of a sphere.
    pub fn frame(&mut self, center: Vec3, radius: f32, aspect: f32) {
        self.focus = center;
        // The narrower direction decides.
        let half = ((FOV_Y / 2.0).tan() * aspect.min(1.0)).atan();
        self.distance = (radius.max(0.01) / half.sin()) * 1.05;
    }

    /// The distance from which this share of the points (0 to 1) can be seen, when
    /// looking at `focus` from the present direction.
    pub fn distance_to_see(
        &self,
        focus: Vec3,
        points: impl Iterator<Item = Vec3>,
        share: f32,
        aspect: f32,
    ) -> Option<f32> {
        let to_eye = self.rotation().inverse();
        let tan = (FOV_Y / 2.0).tan();
        // Each point needs the eye to be this far back.
        let mut needed: Vec<f32> = points
            .map(|p| {
                let p = to_eye * (p - focus);
                p.z + (p.x.abs() / aspect).max(p.y.abs()) / tan
            })
            .collect();
        let last = needed.len().checked_sub(1)?;
        let nth = ((last as f32 * share).ceil() as usize).min(last);
        let (_, &mut distance, _) = needed.select_nth_unstable_by(nth, f32::total_cmp);
        Some(distance.max(0.01))
    }

    /// Turn to look at a place on a globe around the origin from outside it.
    pub fn face(&mut self, place: Vec3) {
        if let Some(out) = place.try_normalize() {
            self.yaw = out.x.atan2(out.z);
            self.pitch = (-out.y.asin()).clamp(-MAX_PITCH, MAX_PITCH);
        }
    }

    /// The yaw and pitch to look at the focus from this side. From right above or below,
    /// it stays turned about as it is.
    pub fn from_side(&self, side: Vec3) -> (f32, f32) {
        let mut camera = *self;
        camera.face(side);
        if side.x == 0.0 && side.z == 0.0 {
            let quarter = std::f32::consts::FRAC_PI_2;
            camera.yaw = (self.yaw / quarter).round() * quarter;
        }
        (camera.yaw, camera.pitch)
    }

    /// Turn toward a yaw and pitch the short way around, as smoothly as [`Self::approach`].
    /// Returns whether it has arrived.
    pub fn turn(&mut self, yaw: f32, pitch: f32, dt: f32) -> bool {
        use std::f32::consts::{PI, TAU};
        let part = 1.0 - (-GLIDE_SPEED * dt).exp();
        let way = (yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        self.yaw += way * part;
        self.pitch += (pitch - self.pitch) * part;
        let close = (way * (1.0 - part)).abs() < 1e-3 && (self.pitch - pitch).abs() < 1e-3;
        if close {
            (self.yaw, self.pitch) = (yaw, pitch);
        }
        close
    }

    /// Glide toward another focus and distance, fast at first and then slowing
    /// down. `dt` is in seconds. Returns whether it has arrived.
    pub fn approach(&mut self, focus: Vec3, distance: f32, dt: f32) -> bool {
        let part = 1.0 - (-GLIDE_SPEED * dt).exp();
        let before = self.focus;
        self.focus = self.focus.lerp(focus, part);
        // By ratio, so zooming in looks as even as zooming out.
        self.distance *= (distance / self.distance).powf(part);
        // Or the rest of the way is too small for the numbers to express.
        let there = self.focus.distance(focus) < distance * 1e-3 || self.focus == before;
        let close = there && (self.distance / distance - 1.0).abs() < 1e-3;
        if close {
            self.focus = focus;
            self.distance = distance;
        }
        close
    }

    /// Let the focus slide sideways in the view, as smoothly as [`Self::approach`].
    /// Returns whether it has arrived.
    pub fn slide(&mut self, aside: f32, dt: f32) -> bool {
        let part = 1.0 - (-GLIDE_SPEED * dt).exp();
        self.aside += (aside - self.aside) * part;
        let close = (self.aside - aside).abs() < 1e-3;
        if close {
            self.aside = aside;
        }
        close
    }

    /// Nothing closer to the eye than this is drawn. It follows the zoom, so
    /// precision holds at any scale.
    pub fn near(&self) -> f32 {
        self.distance * 0.001
    }

    /// Pixels per unit of size at distance 1, for a view `height` pixels tall.
    pub fn focal(&self, height: f32) -> f32 {
        height * 0.5 / (FOV_Y / 2.0).tan()
    }

    /// Where a point appears in a view of `size` (from its top left), and how
    /// many units of `size` one world unit covers there. `None` if it's behind
    /// the eye.
    pub fn to_screen(&self, point: Vec3, size: Vec2) -> Option<(Vec2, f32)> {
        let clip = self.view_proj(size.x / size.y) * point.extend(1.0);
        if clip.w <= self.near() {
            return None;
        }
        let place = Vec2::new(clip.x, -clip.y) / clip.w;
        Some(((place * 0.5 + 0.5) * size, self.focal(size.y) / clip.w))
    }

    /// World to clip space. Depth is reversed (1 at the near plane, 0 at
    /// infinity), which keeps far-apart depths distinct in floating point.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let f = 1.0 / (FOV_Y / 2.0).tan();
        let proj = Mat4::from_cols(
            Vec4::new(f / aspect, 0.0, 0.0, 0.0),
            Vec4::new(0.0, f, 0.0, 0.0),
            // Shifts everything by the same part of the view, however far away it is.
            Vec4::new(-self.aside, 0.0, 0.0, -1.0),
            Vec4::new(0.0, 0.0, self.near(), 0.0),
        );
        proj * Mat4::from_rotation_translation(self.rotation(), self.eye()).inverse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Position on screen (−1..1) and depth.
    fn project(c: &OrbitCamera, p: Vec3, aspect: f32) -> Vec3 {
        let v = c.view_proj(aspect) * p.extend(1.0);
        v.truncate() / v.w
    }

    #[test]
    fn the_focus_is_centered() {
        let c = OrbitCamera {
            focus: Vec3::new(3.0, -2.0, 9.0),
            ..Default::default()
        };
        assert!(project(&c, c.focus, 1.6).truncate().length() < 1e-4);
    }

    #[test]
    fn the_focus_can_be_aside_without_distorting_anything() {
        let middle = OrbitCamera::default();
        let mut aside = middle;
        while !aside.slide(-0.25, 0.016) {}
        assert_eq!(aside.aside, -0.25);
        for p in [Vec3::ZERO, Vec3::new(40.0, -20.0, 90.0)] {
            let moved = project(&aside, p, 1.6) - project(&middle, p, 1.6);
            assert!((moved - Vec3::NEG_X * 0.25).length() < 1e-5, "{moved}");
        }
    }

    #[test]
    fn nearer_things_have_greater_depth() {
        let c = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 10.0,
            ..Default::default()
        };
        let (near, far) = (project(&c, Vec3::Z, 1.0), project(&c, -Vec3::Z, 1.0));
        assert!(near.z > far.z && far.z > 0.0 && near.z < 1.0);
    }

    #[test]
    fn finds_points_on_screen() {
        let c = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            distance: 10.0,
            ..Default::default()
        };
        let size = Vec2::new(400.0, 200.0);
        let (center, scale) = c.to_screen(Vec3::ZERO, size).unwrap();
        assert!((center - Vec2::new(200.0, 100.0)).length() < 1e-3);
        let (up_right, _) = c.to_screen(Vec3::new(1.0, 2.0, 0.0), size).unwrap();
        assert!((up_right - center - Vec2::new(scale, -2.0 * scale)).length() < 1e-2);
        assert_eq!(c.to_screen(Vec3::Z * 11.0, size), None, "behind the eye");
    }

    #[test]
    fn panning_keeps_the_focus_under_the_pointer() {
        let mut c = OrbitCamera::default();
        let start = c.focus;
        // A tenth of the view's height to the right, then down.
        c.pan(Vec2::new(80.0, 40.0), 800.0);
        let p = project(&c, start, 1.0);
        assert!((p.x - 0.2).abs() < 1e-3 && (p.y + 0.1).abs() < 1e-3, "{p}");
    }

    #[test]
    fn looking_around_leaves_the_eye_where_it_is() {
        let mut c = OrbitCamera::default();
        let eye = c.eye();
        let right = c.right();
        c.look(Vec2::new(200.0, 0.0));
        assert!((c.eye() - eye).length() < 1e-3);
        assert!(c.forward().dot(right) > 0.3, "it turns to the right");
        let forward = c.forward();
        c.reach_to(7.0);
        assert!((c.eye() - eye).length() < 1e-3 && c.distance == 7.0);
        assert!((c.focus - eye - forward * 7.0).length() < 1e-3);
    }

    #[test]
    fn framing_fits_a_sphere_in_wide_and_tall_views() {
        for aspect in [0.5, 1.0, 2.0] {
            let mut c = OrbitCamera::default();
            c.frame(Vec3::ONE, 50.0, aspect);
            let r = c.rotation();
            for side in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y] {
                let p = project(&c, c.focus + r * side * 50.0, aspect);
                assert!(p.x.abs() <= 1.0 && p.y.abs() <= 1.0, "{aspect}: {p}");
            }
        }
    }

    #[test]
    fn sees_as_many_points_as_asked() {
        let mut c = OrbitCamera::default();
        let points = || (0..100).map(|i| Vec3::new(i as f32, (i * 7 % 13) as f32, 3.0));
        for (share, expected) in [(1.0, 100), (0.5, 51)] {
            let focus = Vec3::new(20.0, 0.0, 0.0);
            let distance = c.distance_to_see(focus, points(), share, 1.6).unwrap();
            (c.focus, c.distance) = (focus, distance * 1.0001);
            let is_seen = |p: &Vec3| {
                let size = Vec2::new(1.6, 1.0);
                let at = c.to_screen(*p, size).map(|s| s.0);
                at.is_some_and(|at| at.min_element() >= 0.0 && at.x <= 1.6 && at.y <= 1.0)
            };
            assert_eq!(points().filter(is_seen).count(), expected);
        }
        assert_eq!(
            c.distance_to_see(Vec3::ZERO, std::iter::empty(), 1.0, 1.0),
            None
        );
    }

    #[test]
    fn faces_a_place_from_outside() {
        let place = Vec3::new(-3.0, 2.0, 1.0);
        let mut c = OrbitCamera::default();
        c.face(place);
        assert!((c.eye().normalize() - place.normalize()).length() < 1e-4);
        c.face(Vec3::ZERO);
        assert!((c.eye().normalize() - place.normalize()).length() < 1e-4);
    }

    #[test]
    fn turns_to_a_side_the_short_way() {
        let mut c = OrbitCamera {
            yaw: 3.0,
            ..Default::default()
        };
        let side = Vec3::new(-0.5, 0.0, -1.0);
        let (yaw, pitch) = c.from_side(side);
        let mut turned = 0.0;
        for _ in 0..1_000 {
            let before = c.yaw;
            let there = c.turn(yaw, pitch, 0.016);
            if there {
                break;
            }
            turned += (c.yaw - before).abs();
        }
        assert!(turned < 0.7, "{turned}");
        assert!((c.eye().normalize() - side.normalize()).length() < 1e-4);
        // From above, it keeps to the nearest quarter turn.
        c.yaw = 1.7;
        let (yaw, pitch) = c.from_side(Vec3::Y);
        assert_eq!((yaw, pitch), (std::f32::consts::FRAC_PI_2, -MAX_PITCH));
    }

    #[test]
    fn gliding_arrives_at_any_frame_rate() {
        for fps in [10.0, 60.0, 240.0] {
            let mut c = OrbitCamera::default();
            let (focus, mut frames) = (Vec3::new(50.0, -20.0, 5.0), 1);
            while !c.approach(focus, 2.0, 1.0 / fps) {
                frames += 1;
                assert!(frames as f32 / fps < 2.0, "too slow at {fps} FPS");
            }
            assert_eq!((c.focus, c.distance), (focus, 2.0));
            assert!(frames as f32 / fps > 0.3, "too sudden at {fps} FPS");
        }
        // Far out and zoomed in so close that rounding gets in the way.
        let mut c = OrbitCamera::default();
        let arrived = (0..1_000).any(|_| c.approach(Vec3::splat(3_000.3), 0.01, 0.001));
        assert!(!arrived);
        assert!((0..20_000).any(|_| c.approach(Vec3::splat(3_000.3), 0.01, 0.001)));
    }

    #[test]
    fn zoom_and_pitch_stay_in_range() {
        let mut c = OrbitCamera::default();
        c.orbit(Vec2::new(0.0, 1.0e6));
        assert_eq!(c.pitch, -MAX_PITCH);
        c.zoom(0.0);
        c.zoom(f32::NAN);
        assert_eq!(c.distance, 300.0);
        c.zoom(f32::MAX);
        assert_eq!(c.distance, 0.01);
    }
}
