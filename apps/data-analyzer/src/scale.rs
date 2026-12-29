//! How far everything is stretched along x, y and z. Nodes stay as large as they are, so a
//! larger scale makes room between them.

use std::collections::BTreeMap;

use glam::Vec3;

use crate::dataset::Arrangement;

/// Scales stay between these.
pub const LEAST: f32 = 0.05;
pub const MOST: f32 = 200.0;
/// What they're called in project files.
const SCALE: &str = "scale";
const LOCKED: &str = "scale locked";

/// The scales, where 1 is the usual size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    by: [f32; 3],
    /// All three are the same.
    pub locked: bool,
}

impl Default for Scale {
    fn default() -> Self {
        Self {
            by: [1.0; 3],
            locked: true,
        }
    }
}

impl Scale {
    /// The scale along x, y or z.
    pub fn along(&self, axis: usize) -> f32 {
        self.by[axis]
    }

    /// Change the scale along one of them, and the others with it if they're locked.
    pub fn set(&mut self, axis: usize, by: f32) {
        if !by.is_finite() {
            return;
        }
        let by = by.clamp(LEAST, MOST);
        match self.locked {
            true => self.by = [by; 3],
            false => self.by[axis] = by,
        }
    }

    /// Keep all three the same, going by x, or let each have its own.
    pub fn lock(&mut self, locked: bool) {
        self.locked = locked;
        self.set(0, self.by[0]);
    }

    /// What it does to places. Only along axes do the three directions mean anything, so
    /// otherwise x counts for all.
    pub fn stretch(&self, arrangement: Arrangement) -> Vec3 {
        match arrangement {
            Arrangement::Axes => self.by.into(),
            _ => Vec3::splat(self.by[0]),
        }
    }

    /// Write it down for a project.
    pub fn save(&self, put: &mut impl FnMut(&str, String)) {
        let [x, y, z] = self.by;
        put(SCALE, format!("{x} {y} {z}"));
        put(LOCKED, self.locked.to_string());
    }

    /// What a project says, if that makes sense.
    pub fn read(view: &BTreeMap<String, String>) -> Option<Self> {
        let numbers = view.get(SCALE)?.split(' ').map(|n| n.parse().ok());
        let numbers: Vec<f32> = numbers.collect::<Option<_>>()?;
        let by: [f32; 3] = numbers.try_into().ok()?;
        let mut scale = Self {
            by: [1.0; 3],
            locked: false,
        };
        for (axis, by) in by.into_iter().enumerate() {
            scale.set(axis, by);
        }
        if view.get(LOCKED).is_none_or(|v| v != "false") {
            scale.lock(true);
        }
        Some(scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_keeps_all_three_the_same() {
        let mut scale = Scale::default();
        scale.set(2, 3.0);
        assert_eq!(scale.by, [3.0; 3]);
        scale.lock(false);
        scale.set(1, 5.0);
        assert_eq!(scale.by, [3.0, 5.0, 3.0]);
        assert_eq!(scale.stretch(Arrangement::Axes), Vec3::new(3.0, 5.0, 3.0));
        assert_eq!(scale.stretch(Arrangement::Links), Vec3::splat(3.0));
        scale.lock(true);
        assert_eq!(scale.by, [3.0; 3]);
        scale.set(0, f32::NAN);
        scale.set(0, 1e9);
        assert_eq!(scale.by, [MOST; 3]);
    }

    #[test]
    fn projects_keep_it() {
        let mut scale = Scale::default();
        scale.lock(false);
        scale.set(1, 2.5);
        let mut view = BTreeMap::new();
        scale.save(&mut |name, value| {
            view.insert(name.to_string(), value);
        });
        assert_eq!(Scale::read(&view), Some(scale));
        for nonsense in ["", "1 2", "1 x 3", "1 2 3 4"] {
            view.insert(SCALE.into(), nonsense.into());
            assert_eq!(Scale::read(&view), None, "{nonsense}");
        }
    }
}
