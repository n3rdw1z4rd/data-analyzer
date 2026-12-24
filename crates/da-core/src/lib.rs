//! The parts everything else builds on. No GPU or UI dependency.
//!
//! - [`graph`]: the network, with fast lookup of links in both directions.
//! - [`generate`]: networks with planted communities, for tests and benchmarks.
//! - [`hash`], [`rng`]: repeatable randomness. The same seed gives the same
//!   result on every platform.

pub mod generate;
pub mod graph;
pub mod hash;
pub mod rng;

pub use graph::{Graph, GraphError};
pub use rng::Pcg32;
