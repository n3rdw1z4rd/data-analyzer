//! Analysis of networks. No GPU or UI dependency.
//!
//! - [`alike`]: finds nodes with similar details.
//! - [`axes`]: turns columns into positions along x, y and z.
//! - [`layout`]: gives nodes places, so linked ones end up near each other.
//! - [`place`]: puts nodes on a globe, or anywhere, without using links.
//!
//! Work here can take a while, so it takes a callback to report progress and to
//! be told to stop.

pub mod alike;
pub mod axes;
pub mod layout;
mod octree;
pub mod place;
pub mod rule;
