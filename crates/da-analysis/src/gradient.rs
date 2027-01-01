//! Colors that run from low to high.

use serde::{Deserialize, Serialize};

/// The fewest points that still make a gradient.
const LEAST: usize = 2;
/// More points than this couldn't be told apart, or clicked.
pub const MOST: usize = 16;
/// Colors in a [`Gradient::table`].
const STEPS: usize = 256;
/// Red, green and blue as light, how eyes see that, and the other way around.
type Lab = [f32; 3];

/// One color of a gradient, and where it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// From 0, the lowest value, to 1, the highest.
    pub at: f32,
    /// Red, green and blue.
    pub color: [u8; 3],
}

/// Colors for numbers and dates. In between its points, one runs into the next.
// Rust: `from` and `into` have it read and written as a plain list, and what's read goes
// through the checks in `from` below.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Vec<Point>", into = "Vec<Point>")]
pub struct Gradient {
    points: Vec<Point>,
}

impl Default for Gradient {
    /// Blue for cold, by way of orange, to red for hot.
    fn default() -> Self {
        let point = |at, color| Point { at, color };
        Self {
            points: vec![
                point(0.0, [0x2f, 0x7d, 0xf0]),
                point(0.5, [0xf5, 0xa0, 0x30]),
                point(1.0, [0xe0, 0x2c, 0x2c]),
            ],
        }
    }
}

impl From<Vec<Point>> for Gradient {
    /// Files can hold anything, so this leaves out what makes no sense.
    fn from(mut points: Vec<Point>) -> Self {
        points.retain(|p| p.at.is_finite());
        points.truncate(MOST);
        if points.len() < LEAST {
            return Self::default();
        }
        points.iter_mut().for_each(|p| p.at = p.at.clamp(0.0, 1.0));
        points.sort_by(|a, b| a.at.total_cmp(&b.at));
        Self { points }
    }
}

impl From<Gradient> for Vec<Point> {
    fn from(gradient: Gradient) -> Self {
        gradient.points
    }
}

impl Gradient {
    /// Its points, from low to high.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// Whether nobody changed it.
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    /// The color at a place from 0 to 1.
    pub fn color(&self, at: f32) -> [u8; 3] {
        let after = self.points.partition_point(|p| p.at <= at);
        let (Some(low), Some(high)) = (
            after.checked_sub(1).and_then(|i| self.points.get(i)),
            self.points.get(after),
        ) else {
            // Before the first point or past the last.
            let end = after.min(self.points.len() - 1);
            return self.points[end].color;
        };
        let part = (at - low.at) / (high.at - low.at);
        let (a, b) = (to_lab(low.color), to_lab(high.color));
        from_lab(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part))
    }

    /// All its colors in small steps, to look up many quickly.
    pub fn table(&self) -> Vec<[u8; 3]> {
        let at = |i| i as f32 / (STEPS - 1) as f32;
        (0..STEPS).map(|i| self.color(at(i))).collect()
    }

    /// Add a point that changes nothing yet. Returns which one it is, if there was room.
    pub fn add(&mut self, at: f32) -> Option<usize> {
        if self.points.len() >= MOST {
            return None;
        }
        let at = at.clamp(0.0, 1.0);
        let color = self.color(at);
        let place = self.points.partition_point(|p| p.at <= at);
        self.points.insert(place, Point { at, color });
        Some(place)
    }

    /// Give a point another color.
    pub fn paint(&mut self, point: usize, color: [u8; 3]) {
        self.points[point].color = color;
    }

    /// Move a point, as far as those next to it.
    pub fn shift(&mut self, point: usize, at: f32) {
        let low = point.checked_sub(1).map_or(0.0, |i| self.points[i].at);
        let high = self.points.get(point + 1).map_or(1.0, |p| p.at);
        if at.is_finite() {
            self.points[point].at = at.clamp(low, high);
        }
    }

    /// Whether a point can be taken out.
    pub fn can_remove(&self) -> bool {
        self.points.len() > LEAST
    }

    /// Take out a point, unless too few would be left.
    pub fn remove(&mut self, point: usize) {
        if self.can_remove() {
            self.points.remove(point);
        }
    }
}

/// A color as OKLab, where halfway between two colors also looks like it.
/// See <https://bottosson.github.io/posts/oklab/>.
fn to_lab(color: [u8; 3]) -> Lab {
    let [r, g, b] = color.map(|c| {
        let c = f32::from(c) / 255.0;
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_lab([light, a, b]: Lab) -> [u8; 3] {
    let l = (light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let linear = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ];
    linear.map(|c| {
        let c = if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (c.clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_from_one_point_to_the_next() {
        let g = Gradient::default();
        for p in g.points() {
            assert_eq!(g.color(p.at), p.color);
        }
        assert_eq!(g.color(-1.0), g.points()[0].color);
        assert_eq!(g.color(2.0), g.points()[2].color);
        let table = g.table();
        assert_eq!((table[0], table[255]), (g.color(0.0), g.color(1.0)));
        // Between black and white is gray.
        let gray = Gradient::from(vec![
            Point {
                at: 0.0,
                color: [0; 3],
            },
            Point {
                at: 1.0,
                color: [255; 3],
            },
        ]);
        let [r, green, b] = gray.color(0.5);
        assert!(r == green && green == b && (90..110).contains(&r), "{r}");
    }

    #[test]
    fn points_can_be_edited() {
        let mut g = Gradient::default();
        let before = g.color(0.25);
        assert_eq!(g.add(0.25), Some(1));
        assert_eq!(g.color(0.25), before, "a new point changes nothing");
        g.paint(1, [1, 2, 3]);
        assert_eq!(g.color(0.25), [1, 2, 3]);
        // It can't go past the one after it.
        g.shift(1, 0.9);
        assert_eq!(g.points()[1].at, 0.5);
        g.shift(1, f32::NAN);
        g.remove(1);
        assert!(g.is_usual());
        g.remove(1);
        g.remove(0);
        assert_eq!(g.points().len(), 2, "two have to stay");
        while g.add(0.5).is_some() {}
        assert_eq!(g.points().len(), MOST);
    }

    #[test]
    fn files_can_hold_nonsense() {
        let point = |at| Point { at, color: [9; 3] };
        assert!(Gradient::from(vec![]).is_usual());
        assert!(Gradient::from(vec![point(f32::NAN), point(0.5)]).is_usual());
        let g = Gradient::from(vec![point(7.0), point(-1.0), point(0.5)]);
        let at: Vec<f32> = g.points().iter().map(|p| p.at).collect();
        assert_eq!(at, [0.0, 0.5, 1.0]);
    }
}
