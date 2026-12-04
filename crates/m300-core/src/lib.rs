//! Job format, planner and simulator for the Universal Laser Systems M-300.
//!
//! The byte-level format is described in `docs/protocol.md`.

pub mod bitmap;
pub mod decode;
pub mod job;
pub mod plan;
pub mod protocol;
pub mod rle;
pub mod simulate;
