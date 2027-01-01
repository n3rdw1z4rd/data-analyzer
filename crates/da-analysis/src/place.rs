//! Puts nodes in space without using their links.

use std::collections::HashMap;

use da_core::Pcg32;
use da_core::hash::purpose;
use da_core::network::LONGITUDES;

const BALL: u64 = purpose("place in a ball");
const LINE: u64 = purpose("place along a line");
/// Distance between nodes that share a place on the globe.
const SPACING: f32 = 0.2;
/// The angle that spreads points most evenly around a circle, in radians.
pub(crate) const GOLDEN_ANGLE: f32 = 2.399_963;

/// Places for nodes, and which of them have none.
#[derive(Clone, Debug, PartialEq)]
pub struct Places {
    /// One per node. The center for nodes without a place.
    pub at: Vec<[f32; 4]>,
    /// Whether each node has no place, so shouldn't be shown.
    pub missing: Vec<bool>,
}

/// Put nodes on a globe by latitude and longitude, in degrees. North is up (y),
/// and 0°, 0° faces +z. With `apart`, those at the same spot form a small ball around it.
pub fn on_globe(latitude: &[Option<f64>], longitude: &[Option<f64>], apart: bool) -> Places {
    // Bigger with more nodes, so they stay about equally far apart.
    let radius = (0.35 * (latitude.len() as f32).sqrt()).clamp(30.0, 400.0);
    let mut crowd: HashMap<[u64; 2], u32> = HashMap::new();
    let mut at = Vec::with_capacity(latitude.len());
    let mut missing = Vec::with_capacity(latitude.len());
    for (lat, lon) in latitude.iter().zip(longitude) {
        let place = lat.zip(*lon).filter(|(lat, lon)| is_on_earth(*lat, *lon));
        missing.push(place.is_none());
        let Some((lat, lon)) = place else {
            at.push([0.0; 4]);
            continue;
        };
        let already = crowd.entry([lat.to_bits(), lon.to_bits()]).or_default();
        let [x, y, z] = in_crowd(*already);
        *already += u32::from(apart);
        let (lat, lon) = (lat.to_radians() as f32, lon.to_radians() as f32);
        at.push([
            radius * lat.cos() * lon.sin() + x,
            radius * lat.sin() + y,
            radius * lat.cos() * lon.cos() + z,
            0.0,
        ]);
    }
    Places { at, missing }
}

/// Whether these are real coordinates.
pub fn is_on_earth(latitude: f64, longitude: f64) -> bool {
    latitude.abs() <= 90.0 && LONGITUDES.contains(&longitude)
}

/// Longitudes for a flat map. Those that aren't real become unknown. If some are west of 0,
/// the map goes from -180 to 180, and otherwise as far as 360.
pub fn for_map(longitude: &[Option<f64>]) -> Vec<Option<f64>> {
    let real = longitude
        .iter()
        .map(|d| d.filter(|d| LONGITUDES.contains(d)));
    let mut real: Vec<Option<f64>> = real.collect();
    if real.iter().flatten().any(|&d| d < 0.0) {
        let east = real.iter_mut().flatten().filter(|d| **d > 180.0);
        east.for_each(|d| *d -= 360.0);
    }
    real
}

/// Where the nth node at one spot goes, relative to the first: a ball that grows
/// evenly outward.
pub(crate) fn in_crowd(n: u32) -> [f32; 3] {
    let n = n as f32;
    let radius = SPACING * n.cbrt();
    // Goes up and down through the ball as it goes around.
    let height = ((n * 0.754_877_7).fract() * 2.0 - 1.0).clamp(-1.0, 1.0);
    let side = (1.0 - height * height).sqrt();
    let angle = n * GOLDEN_ANGLE;
    [side * angle.cos(), height, side * angle.sin()].map(|v| v * radius)
}

/// Pull apart nodes that share a place, so each can be seen: they form a small
/// ball around it.
pub fn spread(places: &mut Places) {
    let mut crowd: HashMap<[u32; 3], u32> = HashMap::new();
    let shown = places.at.iter_mut().zip(&places.missing);
    for (place, _) in shown.filter(|(_, missing)| !**missing) {
        let spot = [place[0], place[1], place[2]].map(f32::to_bits);
        let already = crowd.entry(spot).or_default();
        let offset = in_crowd(*already);
        *already += 1;
        (0..3).for_each(|i| place[i] += offset[i]);
    }
}

/// Places along a line at random, from -1 to 1. Every `seed` gives others.
pub fn at_random(count: usize, seed: u64) -> impl Iterator<Item = f32> {
    let mut rng = Pcg32::keyed(seed, LINE, &[]);
    (0..count).map(move |_| rng.next_f32() * 2.0 - 1.0)
}

/// Scatter nodes through a ball at random, for when nothing says where they go. With `apart`,
/// none is right on top of another.
pub fn in_ball(count: usize, seed: u64, apart: bool) -> Vec<[f32; 4]> {
    let radius = ball_radius(count);
    let mut rng = Pcg32::keyed(seed, BALL, &[]);
    let mut point = || loop {
        let p: [f32; 3] = std::array::from_fn(|_| rng.next_f32() * 2.0 - 1.0);
        // About half of a cube is ball; try again outside it.
        if p.iter().map(|v| v * v).sum::<f32>() <= 1.0 {
            return [p[0] * radius, p[1] * radius, p[2] * radius, 0.0];
        }
    };
    if !apart {
        return (0..count).map(|_| point()).collect();
    }
    let mut taken = Taken::new(radius, count);
    let mut place = || {
        // There's room for at least every other try, so this hardly ever gives up.
        let mut p = point();
        for _ in 0..TRIES {
            if taken.is_free(p) {
                break;
            }
            p = point();
        }
        taken.add(p);
        p
    };
    (0..count).map(|_| place()).collect()
}

/// How far from the middle [`in_ball`] puts this many nodes at most.
pub fn ball_radius(count: usize) -> f32 {
    // The same scale as a layout: 100,000 nodes in a radius of 100.
    100.0 * (count as f32 / 100_000.0).cbrt()
}

/// Nodes at random are at least this far apart, if they should be.
const APART: f32 = 1.7;
/// How often to look for another place for a node.
const TRIES: usize = 40;

/// Which places are taken, in cells so that only those nearby have to be compared.
struct Taken {
    radius: f32,
    /// How many cells there are in each direction.
    side: usize,
    cells: Vec<Vec<[f32; 3]>>,
}

impl Taken {
    /// How large each cell is.
    const CELL: f32 = 2.0 * APART;

    fn new(radius: f32, count: usize) -> Self {
        let side = if count == 0 {
            0
        } else {
            (2.0 * radius / Self::CELL) as usize + 1
        };
        Self {
            radius,
            side,
            cells: vec![Vec::new(); side.pow(3)],
        }
    }

    /// The cells from `p` less `by` to `p` plus `by`, in one direction.
    fn range(&self, p: f32, by: f32) -> std::ops::RangeInclusive<usize> {
        // Rust: a negative number becomes 0 when it's turned into a `usize`.
        let cell = |p: f32| (((p + self.radius) / Self::CELL) as usize).min(self.side - 1);
        cell(p - by)..=cell(p + by)
    }

    fn cell(&self, [x, y, z]: [usize; 3]) -> usize {
        (x * self.side + y) * self.side + z
    }

    fn is_free(&self, [x, y, z, _]: [f32; 4]) -> bool {
        let is_far = |o: &[f32; 3]| {
            (o[0] - x).powi(2) + (o[1] - y).powi(2) + (o[2] - z).powi(2) >= APART * APART
        };
        self.range(x, APART).all(|i| {
            self.range(y, APART).all(|j| {
                let mut row = self.range(z, APART);
                row.all(|k| self.cells[self.cell([i, j, k])].iter().all(is_far))
            })
        })
    }

    fn add(&mut self, [x, y, z, _]: [f32; 4]) {
        let at = [x, y, z].map(|p| *self.range(p, 0.0).start());
        let cell = self.cell(at);
        self.cells[cell].push([x, y, z]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longitudes_go_either_way_around() {
        let globe = |lon| on_globe(&[Some(10.0)], &[Some(lon)], true).at[0];
        let (west, east) = (globe(-85.0), globe(275.0));
        assert!((0..3).all(|i| (west[i] - east[i]).abs() < 1e-3));
        assert!(is_on_earth(0.0, 360.0) && !is_on_earth(0.0, 361.0) && !is_on_earth(0.0, -181.0));
        let map = |all: &[f64]| for_map(&all.iter().copied().map(Some).collect::<Vec<_>>());
        assert_eq!(map(&[0.0, 275.0, 999.0]), [Some(0.0), Some(275.0), None]);
        assert_eq!(map(&[-10.0, 275.0]), [Some(-10.0), Some(-85.0)]);
    }

    #[test]
    fn places_at_random_fill_the_line() {
        let some: Vec<f32> = at_random(1_000, 1).collect();
        assert!(
            some.iter()
                .eq(at_random(1_000, 1).collect::<Vec<_>>().iter())
        );
        assert!(
            some.iter()
                .ne(at_random(1_000, 2).collect::<Vec<_>>().iter())
        );
        assert!(some.iter().all(|p| (-1.0..=1.0).contains(p)));
        for quarter in [-1.0, -0.5, 0.0, 0.5] {
            let there = |p: &&f32| (quarter..quarter + 0.5).contains(*p);
            assert!((200..300).contains(&some.iter().filter(there).count()));
        }
    }

    #[test]
    fn north_is_up_and_east_is_right() {
        let lat = [0.0, 90.0, 0.0, 0.0].map(Some);
        let lon = [0.0, 0.0, 90.0, 180.0].map(Some);
        let places = on_globe(&lat, &lon, true);
        let expected = [[0, 0, 30], [0, 30, 0], [30, 0, 0], [0, 0, -30]];
        for (place, expected) in places.at.iter().zip(expected) {
            for i in 0..3 {
                assert!((place[i] - expected[i] as f32).abs() < 1e-3, "{place:?}");
            }
        }
    }

    #[test]
    fn impossible_places_are_missing() {
        let lat = [Some(91.0), None, Some(5.0), Some(5.0)];
        let lon = [Some(0.0), Some(0.0), Some(-181.0), Some(-180.0)];
        assert_eq!(
            on_globe(&lat, &lon, true).missing,
            [true, true, true, false]
        );
    }

    #[test]
    fn nodes_at_one_spot_spread_a_little() {
        let places = on_globe(&[Some(47.6); 500], &[Some(-122.3); 500], true).at;
        let distance =
            |a: [f32; 4], b: [f32; 4]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt();
        for (i, a) in places.iter().enumerate() {
            assert!(distance(*a, places[0]) < 1.7);
            assert!(places[..i].iter().all(|b| distance(*a, *b) > 0.02), "{i}");
        }
        // Or not at all.
        let exact = on_globe(&[Some(47.6); 3], &[Some(-122.3); 3], false).at;
        assert!(exact.iter().all(|p| *p == exact[0]));
    }

    #[test]
    fn places_at_random_can_keep_apart() {
        let closest = |places: &[[f32; 4]]| {
            let pairs = (0..places.len()).flat_map(|i| (0..i).map(move |j| (i, j)));
            let away = |(i, j): (usize, usize)| {
                let d = (0..3).map(|k| (places[i][k] - places[j][k]).powi(2));
                d.sum::<f32>().sqrt()
            };
            pairs.map(away).fold(f32::MAX, f32::min)
        };
        let apart = in_ball(3_000, 1, true);
        assert!(closest(&apart) >= APART && apart == in_ball(3_000, 1, true));
        assert!(closest(&in_ball(3_000, 1, false)) < APART / 2.0);
    }

    #[test]
    fn a_ball_is_filled_evenly_and_repeatably() {
        let places = in_ball(100_000, 1, false);
        assert!(places == in_ball(100_000, 1, false));
        let length = |p: &[f32; 4]| p.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!(places.iter().all(|p| length(p) <= 100.0));
        let inner = places.iter().filter(|p| length(p) < 50.0).count();
        assert!((11_500..13_500).contains(&inner), "an eighth, not {inner}");
        assert!(in_ball(0, 1, true).is_empty());
    }
}
