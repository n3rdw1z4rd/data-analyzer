//! Analysis of networks. No GPU or UI dependency.
//!
//! - [`layout`]: gives nodes places, so linked ones end up near each other.
//!
//! Work here can take a while, so it takes a callback to report progress and to
//! be told to stop.

pub mod layout;
mod octree;
