//! Times the layout of the full-size generated network, and shows how well its
//! planted communities come apart as it goes:
//!
//! ```bash
//! cargo run --release -p da-analysis --example layout_speed
//! ```

use std::time::Instant;

use da_analysis::layout::{Layout, Next};
use da_core::Pcg32;
use da_core::generate::Planted;

fn main() {
    let net = Planted::default().generate().expect("valid settings");
    let nodes = net.graph.node_count();
    let start = Instant::now();
    Layout::default().run(&net.graph, |step, so_far| {
        if step % 40 == 0 {
            let places = so_far();
            let mut rng = Pcg32::new(1, 1);
            let mut sums = [(0.0, 0.0); 2];
            for _ in 0..200_000 {
                let [a, b] = [rng.below(nodes) as usize, rng.below(nodes) as usize];
                let d2: f32 = (0..3).map(|i| (places[a][i] - places[b][i]).powi(2)).sum();
                let sum = &mut sums[usize::from(net.community[a] == net.community[b])];
                *sum = (sum.0 + d2.sqrt(), sum.1 + 1.0);
            }
            let [other, same] = sums.map(|(total, count)| total / count);
            println!(
                "step {step}: {:.1} s, different communities are {:.2} times as far apart",
                start.elapsed().as_secs_f32(),
                other / same
            );
        }
        Next::Continue
    });
}
