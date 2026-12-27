//! Draws large networks with wgpu, into a texture the UI can show.
//!
//! The whole network is a few GPU buffers. The shader reads them directly and
//! builds each node and link itself, so drawing 100,000 nodes is one call.
//!
//! No UI dependency: the app hands over a device and shows the result.

mod camera;
mod renderer;

pub use camera::OrbitCamera;
pub use renderer::{
    ChosenLink, FrameInput, MARKED, NetworkRenderer, NodeStyle, Settings, UnsupportedGpu,
};
