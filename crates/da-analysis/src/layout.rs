//! Places nodes so that linked ones are near each other and the rest spread out.
//!
//! Every node pushes all others away, links pull their ends together, and a weak
//! pull to the middle keeps separate pieces from drifting off. Repeating that
//! small step many times untangles the network. This is the ForceAtlas2 method
//! (Jacomy and others, 2014) in three dimensions.
//!
//! The same network always gets the same layout, on any number of threads.

use da_core::Graph;
use da_core::Pcg32;
use da_core::hash::purpose;
use rayon::prelude::*;

use crate::octree::{Octree, Point};

const START: u64 = purpose("layout start");
/// How coarsely far-away nodes are grouped. Higher is faster and rougher.
const ACCURACY: f32 = 1.1;
/// How strongly everything is pulled to the middle.
const GRAVITY: f32 = 0.5;
/// How much wobbling is allowed before nodes slow down.
const TOLERANCE: f32 = 1.0;
/// Fewer nodes than this aren't worth sharing between threads one by one.
const BATCH: usize = 256;

/// How to lay out a network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Steps to take. More untangle it better, up to a point.
    pub steps: u32,
    /// Decides the starting places.
    pub seed: u64,
    /// Which of x, y and z to use. The others stay 0, for something else to fill.
    pub free: [bool; 3],
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            steps: 200,
            seed: 1,
            free: [true; 3],
        }
    }
}

/// Whether to go on, returned by the progress callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Take the next step.
    Continue,
    /// Stop, keeping the places so far.
    Stop,
}

/// Work in progress.
struct State {
    places: Vec<Point>,
    /// Heavier nodes push harder: 1 + the number of links.
    mass: Vec<f32>,
    force: Vec<Point>,
    last_force: Vec<Point>,
    /// The global speed limit.
    speed: f32,
    tree: Octree,
    free: [bool; 3],
}

impl Layout {
    /// Lay out `graph`. After each step, `progress` gets the number of steps
    /// done and a way to get the places so far, and says whether to go on.
    ///
    /// The fourth number of each place is 0, for the 4D views to use later.
    pub fn run(
        &self,
        graph: &Graph,
        mut progress: impl FnMut(u32, &dyn Fn() -> Vec<[f32; 4]>) -> Next,
    ) -> Vec<[f32; 4]> {
        let mut state = State::new(graph, self.seed, self.free);
        for step in 1..=self.steps {
            state.step(graph);
            if progress(step, &|| state.scaled()) == Next::Stop {
                break;
            }
        }
        state.scaled()
    }
}

/// Distance from the origin.
fn length(v: &Point) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

impl State {
    fn new(graph: &Graph, seed: u64, free: [bool; 3]) -> Self {
        let n = graph.node_count();
        let mut rng = Pcg32::keyed(seed, START, &[]);
        let spread = (n as f32).sqrt();
        Self {
            places: (0..n)
                .map(|_| std::array::from_fn(|i| if free[i] { rng.bell() * spread } else { 0.0 }))
                .collect(),
            mass: (0..n)
                .map(|i| 1.0 + (graph.outgoing(i).len() + graph.incoming(i).len()) as f32)
                .collect(),
            force: vec![[0.0; 3]; n as usize],
            last_force: vec![[0.0; 3]; n as usize],
            speed: 1.0,
            tree: Octree::default(),
            free,
        }
    }

    /// The total force on one node.
    fn force_on(&self, graph: &Graph, node: u32) -> Point {
        let (at, mass) = (self.places[node as usize], self.mass[node as usize]);
        let mut force = self.tree.push(at, ACCURACY).map(|v| v * mass);
        let links = graph.links();
        let out = graph.outgoing(node).iter().map(|&l| links[l as usize][1]);
        let back = graph.incoming(node).iter().map(|&l| links[l as usize][0]);
        for other in out.chain(back) {
            let to = self.places[other as usize];
            for i in 0..3 {
                force[i] += to[i] - at[i];
            }
        }
        let pull = GRAVITY * mass / length(&at).max(1e-3);
        for i in 0..3 {
            force[i] -= at[i] * pull;
        }
        force
    }

    /// Move every node a little.
    fn step(&mut self, graph: &Graph) {
        std::mem::swap(&mut self.force, &mut self.last_force);
        self.tree.build(&self.places, &self.mass);
        // Rust: `force` is moved out so threads can write to it while they all
        // read the rest of `self`. Each writes only its own nodes, so the result
        // doesn't depend on how the work is shared out.
        let mut force = std::mem::take(&mut self.force);
        force
            .par_iter_mut()
            .with_min_len(BATCH)
            .enumerate()
            .for_each(|(node, f)| *f = self.force_on(graph, node as u32));
        self.force = force;

        // A node whose force keeps changing direction is swinging back and forth
        // and should slow down. One that keeps going the same way can speed up.
        // Added up in order, on one thread, since rounding depends on the order.
        let swing = |i: usize| -> f32 {
            let (a, b) = (&self.force[i], &self.last_force[i]);
            length(&std::array::from_fn(|k| a[k] - b[k]))
        };
        let (mut swinging, mut going) = (0.0f64, 0.0f64);
        for i in 0..self.places.len() {
            let (a, b) = (&self.force[i], &self.last_force[i]);
            let same: Point = std::array::from_fn(|k| a[k] + b[k]);
            swinging += (self.mass[i] * swing(i)) as f64;
            going += (self.mass[i] * length(&same) * 0.5) as f64;
        }
        let target = TOLERANCE * (going / swinging.max(1e-9)) as f32;
        // Rises gently, so one good step doesn't send everything flying.
        self.speed = target.min(self.speed * 1.5).max(1e-4);
        let moves: Vec<f32> = (0..self.places.len())
            .map(|i| self.speed / (1.0 + self.speed * swing(i).sqrt()))
            .collect();
        for ((place, force), by) in self.places.iter_mut().zip(&self.force).zip(moves) {
            for i in 0..3 {
                // A direction that isn't free has no force, up to rounding.
                if self.free[i] {
                    place[i] += force[i] * by;
                }
            }
        }
    }

    /// The places, centered and scaled so that nodes are about equally far apart
    /// whatever the size of the network.
    fn scaled(&self) -> Vec<[f32; 4]> {
        let n = self.places.len().max(1) as f64;
        let mut center = [0.0f64; 3];
        for p in &self.places {
            (0..3).for_each(|i| center[i] += p[i] as f64 / n);
        }
        let mut spread = 0.0f64;
        for p in &self.places {
            spread += (0..3).fold(0.0, |s, i| s + (p[i] as f64 - center[i]).powi(2)) / n;
        }
        // The same scale as generated networks: 100,000 nodes in a radius of
        // about 100.
        let wanted = 65.0 * cube_root(n / 100_000.0);
        let scale = wanted / spread.sqrt().max(1e-9);
        self.places
            .iter()
            .map(|p| {
                let at = |i: usize| ((p[i] as f64 - center[i]) * scale) as f32;
                [at(0), at(1), at(2), 0.0]
            })
            .collect()
    }
}

/// Newton's method, because `cbrt` may round differently between systems.
fn cube_root(x: f64) -> f64 {
    let mut r = x.max(1.0);
    for _ in 0..200 {
        r = (2.0 * r + x / (r * r)) / 3.0;
    }
    r
}

/// The nodes that have links, and the graph between them. Laying out only those
/// is quicker, and the others can't get in their way.
pub fn only_linked(graph: &Graph) -> (Vec<u32>, Graph) {
    let has_links = |&n: &u32| !graph.outgoing(n).is_empty() || !graph.incoming(n).is_empty();
    let nodes: Vec<u32> = (0..graph.node_count()).filter(has_links).collect();
    let mut place = vec![0; graph.node_count() as usize];
    for (&node, i) in nodes.iter().zip(0..) {
        place[node as usize] = i;
    }
    let links = graph.links().iter().map(|l| l.map(|n| place[n as usize]));
    let smaller = Graph::new(nodes.len() as u32, links.collect());
    (nodes, smaller.expect("every end of a link was numbered"))
}

#[cfg(test)]
mod tests {
    use da_core::generate::Planted;

    use super::*;

    fn lay_out(graph: &Graph, steps: u32) -> Vec<[f32; 4]> {
        let layout = Layout {
            steps,
            ..Layout::default()
        };
        layout.run(graph, |_, _| Next::Continue)
    }

    fn distance(a: [f32; 4], b: [f32; 4]) -> f32 {
        length(&std::array::from_fn(|i| a[i] - b[i]))
    }

    #[test]
    fn a_line_unrolls() {
        let n = 30;
        let g = Graph::new(n, (1..n).map(|i| [i - 1, i]).collect()).unwrap();
        let p = lay_out(&g, 1_000);
        let ends = distance(p[0], p[n as usize - 1]);
        let step = distance(p[14], p[15]);
        assert!(ends > 12.0 * step, "{ends} {step}");
    }

    #[test]
    fn a_ring_closes() {
        let n = 30;
        let g = Graph::new(n, (0..n).map(|i| [i, (i + 1) % n]).collect()).unwrap();
        let p = lay_out(&g, 1_000);
        // The opposite side is the farthest from every node, more or less.
        for i in 0..n as usize {
            let far = distance(p[i], p[(i + 15) % 30]);
            assert!(far > 3.0 * distance(p[i], p[(i + 1) % 30]), "node {i}");
        }
    }

    #[test]
    fn communities_come_apart() {
        let settings = Planted {
            nodes: 2_000,
            links: 10_000,
            communities: 8,
            internal_percent: 90,
            seed: 3,
        };
        let net = settings.generate().unwrap();
        let p = lay_out(&net.graph, 300);
        // Compare random pairs in the same community and in different ones.
        let mut rng = Pcg32::new(9, 9);
        let (mut same, mut other) = ((0.0, 0), (0.0, 0));
        for _ in 0..20_000 {
            let [a, b] = [rng.below(2_000) as usize, rng.below(2_000) as usize];
            let together = net.community[a] == net.community[b];
            let sum = if together { &mut same } else { &mut other };
            sum.0 += distance(p[a], p[b]);
            sum.1 += 1;
        }
        let (same, other) = (same.0 / same.1 as f32, other.0 / other.1 as f32);
        assert!(other > 1.8 * same, "same {same}, different {other}");
    }

    #[test]
    fn the_same_on_any_number_of_threads() {
        let settings = Planted {
            nodes: 3_000,
            links: 9_000,
            ..Planted::default()
        };
        let graph = settings.generate().unwrap().graph;
        let with = |threads| {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
            pool.build().unwrap().install(|| lay_out(&graph, 20))
        };
        assert!(with(1) == with(4));
    }

    #[test]
    fn leaves_out_nodes_without_links() {
        let g = Graph::new(6, vec![[5, 2], [2, 2], [3, 5]]).unwrap();
        let (nodes, smaller) = only_linked(&g);
        assert_eq!(nodes, [2, 3, 5]);
        assert_eq!(smaller.links(), [[2, 0], [0, 0], [1, 2]]);
        let (nodes, smaller) = only_linked(&Graph::new(4, vec![]).unwrap());
        assert_eq!((nodes.len(), smaller.node_count()), (0, 0));
    }

    #[test]
    fn can_leave_directions_out() {
        let n = 30;
        let g = Graph::new(n, (0..n).map(|i| [i, (i + 1) % n]).collect()).unwrap();
        let layout = Layout {
            free: [false, true, true],
            ..Layout::default()
        };
        let p = layout.run(&g, |_, _| Next::Continue);
        assert!(p.iter().all(|p| p[0] == 0.0));
        assert!(
            distance(p[0], p[15]) > 3.0 * distance(p[0], p[1]),
            "still a ring"
        );
    }

    #[test]
    fn stops_when_told() {
        let g = Graph::new(3, vec![[0, 1]]).unwrap();
        let mut steps = 0;
        let places = Layout::default().run(&g, |step, so_far| {
            steps = step;
            assert_eq!(so_far().len(), 3);
            if step == 5 {
                Next::Stop
            } else {
                Next::Continue
            }
        });
        assert_eq!((steps, places.len()), (5, 3));
    }

    #[test]
    fn odd_networks_work() {
        for (nodes, links) in [
            (0, vec![]),
            (1, vec![]),
            (1, vec![[0, 0]]),
            (2, vec![[0, 1]; 100]),
            (500, vec![]),
        ] {
            let places = lay_out(&Graph::new(nodes, links).unwrap(), 50);
            assert_eq!(places.len(), nodes as usize);
            assert!(places.iter().flatten().all(|v| v.is_finite()), "{nodes}");
        }
    }

    #[test]
    fn cube_roots_are_right() {
        for x in [1e-5, 0.0065, 1.0, 27.0, 1e6] {
            assert!((cube_root(x) / x.cbrt() - 1.0).abs() < 1e-12, "{x}");
        }
    }
}
