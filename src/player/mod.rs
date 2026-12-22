//! The playback state the interface drives. Nothing in here refers to the UI toolkit.

pub mod queue;
pub mod shuffle;

pub use queue::Repeat;
