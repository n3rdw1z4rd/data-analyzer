//! Analysis of networks. No GPU or UI dependency.
//!
//! - [`alike`]: finds nodes with similar details.
//! - [`axes`]: turns columns into positions along x, y and z.
//! - [`communities`]: finds groups of nodes that belong together.
//! - [`extract`]: reads numbers and times out of text.
//! - [`filter`]: filters made of tools joined by wires.
//! - [`keys`]: finds the nodes that matter most to a network.
//! - [`layers`]: sorts dependencies into layers, and finds what goes in circles.
//! - [`layout`]: gives nodes places, so linked ones end up near each other.
//! - [`linking`]: makes the links that tools ask for.
//! - [`odd`]: finds links and nodes that don't fit, compared with chance.
//! - [`orbits`]: puts moons around planets, and planets around their star.
//! - [`place`]: puts nodes on a globe, or anywhere, without using links.
//! - [`rule`]: links every pair of nodes with similar details.
//!
//! Work here can take a while, so it takes a callback to report progress and to
//! be told to stop.

pub mod alike;
pub mod axes;
pub mod communities;
pub mod extract;
pub mod filter;
pub mod folders;
pub mod gradient;
pub mod keys;
pub mod layers;
pub mod layout;
pub mod linking;
pub mod moves;
mod octree;
pub mod odd;
pub mod orbits;
pub mod place;
pub mod rule;
