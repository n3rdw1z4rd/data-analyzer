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
/// and 0°, 0° faces +z. Those at the same spot form a small ball around it.
pub fn on_globe(latitude: &[Option<f64>], longitude: &[Option<f64>]) -> Places {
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
        *already += 1;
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

/// Scatter nodes through a ball at random, for when nothing says where they go.
pub fn in_ball(count: usize, seed: u64) -> Vec<[f32; 4]> {
    // The same scale as a layout: 100,000 nodes in a radius of 100.
    let radius = 100.0 * (count as f32 / 100_000.0).cbrt();
    let mut rng = Pcg32::keyed(seed, BALL, &[]);
    let mut point = || loop {
        let p: [f32; 3] = std::array::from_fn(|_| rng.next_f32() * 2.0 - 1.0);
        // About half of a cube is ball; try again outside it.
        if p.iter().map(|v| v * v).sum::<f32>() <= 1.0 {
            return [p[0] * radius, p[1] * radius, p[2] * radius, 0.0];
        }
    };
    (0..count).map(|_| point()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longitudes_go_either_way_around() {
        let globe = |lon| on_globe(&[Some(10.0)], &[Some(lon)]).at[0];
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
        let places = on_globe(&lat, &lon);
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
        assert_eq!(on_globe(&lat, &lon).missing, [true, true, true, false]);
    }

    #[test]
    fn nodes_at_one_spot_spread_a_little() {
        let places = on_globe(&[Some(47.6); 500], &[Some(-122.3); 500]).at;
        let distance =
            |a: [f32; 4], b: [f32; 4]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt();
        for (i, a) in places.iter().enumerate() {
            assert!(distance(*a, places[0]) < 1.7);
            assert!(places[..i].iter().all(|b| distance(*a, *b) > 0.02), "{i}");
        }
    }

    #[test]
    fn a_ball_is_filled_evenly_and_repeatably() {
        let places = in_ball(100_000, 1);
        assert!(places == in_ball(100_000, 1));
        let length = |p: &[f32; 4]| p.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!(places.iter().all(|p| length(p) <= 100.0));
        let inner = places.iter().filter(|p| length(p) < 50.0).count();
        assert!((11_500..13_500).contains(&inner), "an eighth, not {inner}");
        assert!(in_ball(0, 1).is_empty());
    }
}
