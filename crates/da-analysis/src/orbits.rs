//! Puts bodies where their orbits say, around whatever each of them orbits.
//!
//! Directions are real, but distances aren't: space is so empty that nothing could be
//! seen. Those from the center go by their square root, and those of moons are stretched
//! far more, just enough to see them around their planet.

use da_core::{Network, Values};

use crate::place::{GOLDEN_ANGLE, Places};

/// How far out something at the Earth's distance from the Sun is.
const EARTH: f64 = 12.0;
/// Kilometers in an astronomical unit, the Earth's distance from the Sun.
const UNIT: f64 = 149_597_870.7;

/// What the columns that describe orbits are called: the distance, and then angles in
/// degrees, except for the eccentricity.
const DISTANCE: &str = "distance (AU)";
const ECCENTRICITY: &str = "eccentricity";
const INCLINATION: &str = "inclination";
const NODE: &str = "ascending node";
const PERIAPSIS: &str = "periapsis";
const ANOMALY: &str = "mean anomaly";

/// The numbers of a column, if there is such a column.
fn numbers<'a>(network: &'a Network, name: &str) -> Option<&'a [Option<f64>]> {
    let column = network.columns.iter().find(|c| c.name == name)?;
    match &column.values {
        Values::Number(numbers) => Some(numbers),
        _ => None,
    }
}

/// Whether a network has columns that describe orbits.
pub fn has_orbits(network: &Network) -> bool {
    [DISTANCE, ANOMALY]
        .iter()
        .all(|name| numbers(network, name).is_some())
}

/// The columns that describe orbits, of those that a network has.
pub fn columns(network: &Network) -> Vec<&'static str> {
    let all = [
        DISTANCE,
        ANOMALY,
        ECCENTRICITY,
        INCLINATION,
        NODE,
        PERIAPSIS,
    ];
    let is_there = |name: &&str| numbers(network, name).is_some();
    all.into_iter().filter(is_there).collect()
}

/// Put every node on its orbit around what its first link leads to, looking only at the
/// first `directed` links. What orbits nothing is in the middle. `None` without
/// [`has_orbits`].
pub fn around(network: &Network, directed: usize) -> Option<Places> {
    if !has_orbits(network) {
        return None;
    }
    let column = |name| numbers(network, name);
    let distance = column(DISTANCE)?;
    let angles = [ECCENTRICITY, INCLINATION, NODE, PERIAPSIS, ANOMALY].map(column);
    let count = network.names.len();
    let mut center: Vec<Option<u32>> = vec![None; count];
    let mut children: Vec<Vec<u32>> = vec![Vec::new(); count];
    for &[body, around] in network.graph.links().iter().take(directed) {
        if body != around && center[body as usize].is_none() {
            center[body as usize] = Some(around);
            children[around as usize].push(body);
        }
    }

    let mut places = Places {
        at: vec![[0.0; 4]; count],
        missing: vec![true; count],
    };
    // From the middle outwards. Bodies that orbit each other in a circle are never
    // reached, so they stay missing.
    let is_middle = |n: &u32| center[*n as usize].is_none();
    let mut open: Vec<(u32, u32)> = (0..count as u32)
        .filter(is_middle)
        .map(|n| (n, 0))
        .collect();
    while let Some((body, depth)) = open.pop() {
        places.missing[body as usize] = false;
        let middle = places.at[body as usize];
        // Clear of the body itself, which is larger with more around it.
        let clear = 0.4 + 0.08 * (children[body as usize].len() as f64).sqrt();
        for (i, &child) in children[body as usize].iter().enumerate() {
            let c = child as usize;
            let angle = |k: usize| angles[k].and_then(|column| column[c]);
            // Those with an unknown place on their orbit are spread around evenly.
            let anywhere = (i as f64 * GOLDEN_ANGLE as f64).to_degrees();
            let [x, y, z] = on_orbit(
                angle(0).unwrap_or(0.0),
                [angle(1), angle(2), angle(3)].map(|a| a.unwrap_or(0.0)),
                angle(4).unwrap_or(anywhere),
            );
            let real = distance[c].unwrap_or(0.0).max(0.0);
            let far = (x * x + y * y + z * z).sqrt();
            let shown = if depth == 0 {
                EARTH * (real * far).sqrt()
            } else {
                clear + 0.5 * (real * far * UNIT / 100_000.0).ln_1p()
            };
            let scale = if far > 0.0 { shown / far } else { 0.0 };
            // The plane of the Earth's orbit is level, and north of it is up.
            let step = [x * scale, z * scale, -y * scale];
            for k in 0..3 {
                places.at[c][k] = middle[k] + step[k] as f32;
            }
            open.push((child, depth + 1));
        }
    }
    Some(places)
}

/// Where a body is on its orbit, if that's 1 long from the middle to its far end. The
/// angles are the inclination, the ascending node and the periapsis.
fn on_orbit(eccentricity: f64, angles: [f64; 3], mean_anomaly: f64) -> [f64; 3] {
    // Larger ones aren't orbits, but ways to pass by only once.
    let e = eccentricity.clamp(0.0, 0.999);
    let mean = mean_anomaly.to_radians().rem_euclid(std::f64::consts::TAU);
    // How far along it is, by Kepler's equation. That has no plain solution, so halve
    // the range it can be in until that hardly matters.
    let (mut low, mut high) = (0.0, std::f64::consts::TAU);
    for _ in 0..50 {
        let middle = (low + high) / 2.0;
        if middle - e * middle.sin() < mean {
            low = middle;
        } else {
            high = middle;
        }
    }
    let (sin, cos) = low.sin_cos();
    let (along, across) = (cos - e, (1.0 - e * e).sqrt() * sin);
    // Then turn the orbit the way it lies in space.
    let [(si, ci), (sn, cn), (sp, cp)] = angles.map(|a| a.to_radians().sin_cos());
    let (u, v) = (along * cp - across * sp, along * sp + across * cp);
    [u * cn - v * ci * sn, u * sn + v * ci * cn, v * si]
}

#[cfg(test)]
mod tests {
    use da_core::{Column, Graph};

    use super::*;

    fn network(links: Vec<[u32; 2]>, columns: &[(&str, &[f64])]) -> Network {
        let count = columns[0].1.len();
        let column = |(name, values): &(&str, &[f64])| Column {
            name: name.to_string(),
            values: Values::Number(values.iter().map(|&v| Some(v)).collect()),
        };
        let strength = vec![1.0; links.len()];
        Network::new(
            Graph::new(count as u32, links).unwrap(),
            (0..count).map(|n| n.to_string()).collect(),
            strength,
            columns.iter().map(column).collect(),
        )
        .unwrap()
    }

    fn far([a, b]: [[f32; 4]; 2]) -> f32 {
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
    }

    #[test]
    fn follows_keplers_laws() {
        let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9);
        // A circle, a quarter of the way around.
        assert!(near(on_orbit(0.0, [0.0; 3], 90.0), [0.0, 1.0, 0.0]));
        // Nearest and farthest.
        assert!(near(on_orbit(0.5, [0.0; 3], 0.0), [0.5, 0.0, 0.0]));
        assert!(near(on_orbit(0.5, [0.0; 3], 180.0), [-1.5, 0.0, 0.0]));
        // Standing upright, it's highest a quarter of the way.
        let up = on_orbit(0.0, [90.0, 0.0, 0.0], 90.0);
        assert!(near(up, [0.0, 0.0, 1.0]));
        // Mars in an example that's worked out in many textbooks: a mean anomaly of 27
        // degrees at an eccentricity of 0.5 makes 48.4342 on the circle around it.
        let [x, ..] = on_orbit(0.5, [0.0; 3], 27.0);
        assert!(((x + 0.5).acos().to_degrees() - 48.4342).abs() < 1e-3);
    }

    #[test]
    fn moons_are_around_their_planet() {
        // A sun, a planet and its moon, and two that orbit each other.
        let n = network(
            vec![[2, 1], [1, 0], [3, 4], [4, 3]],
            &[
                (DISTANCE, &[0.0, 4.0, 0.01, 1.0, 1.0]),
                (ANOMALY, &[0.0, 0.0, 90.0, 0.0, 0.0]),
            ],
        );
        let places = around(&n, 4).unwrap();
        assert_eq!(places.missing, [false, false, false, true, true]);
        assert_eq!(places.at[0], [0.0; 4]);
        assert!((far([places.at[0], places.at[1]]) - 24.0).abs() < 1e-4);
        assert!(far([places.at[1], places.at[2]]) < 3.0);
        // Links without a direction don't say what orbits what.
        assert!(!around(&n, 0).unwrap().missing.contains(&true));
        assert!(!has_orbits(&network(vec![], &[(DISTANCE, &[1.0])])));
    }
}
