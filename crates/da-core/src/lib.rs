//! The parts everything else builds on. No GPU or UI dependency.
//!
//! - [`graph`]: the network, with fast lookup of links in both directions.
//! - [`network`]: a graph with names, strengths and columns of details.
//! - [`generate`]: networks with planted communities, for tests and benchmarks.
//! - [`sample`]: made-up rows without links, to try things on.
//! - [`history`]: a network at several moments, and what changed between them.
//! - [`language`]: which language a file is in.
//! - [`time`]: reading and writing dates.
//! - [`words`]: long lists of text, in little memory.
//! - [`hash`], [`rng`]: repeatable randomness. The same seed gives the same
//!   result on every platform.

pub mod compare;
pub mod generate;
pub mod graph;
pub mod hash;
pub mod history;
pub mod language;
pub mod network;
pub mod order;
pub mod repository;
pub mod rng;
pub mod sample;
pub mod time;
pub mod words;

pub use compare::Comparison;
pub use graph::{Graph, GraphError};
pub use history::History;
pub use network::{Column, Kind, Network, Summary, Values};
pub use repository::Repository;
pub use rng::Pcg32;
pub use words::{Texts, Words};
