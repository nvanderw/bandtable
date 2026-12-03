//! The synth: wavetables, a voice pool, an event queue and a table of patches, tied together.
//!
//! **Real-time contract.** [`Synth::new`] does all the allocation: the tables, the voices, the
//! fixed-capacity event queue and a scratch block. [`Synth::schedule`] returns `Err(QueueFull)`
//! rather than growing the queue. [`Synth::render`] applies events at their exact sample offsets
//! within the block, mixes each voice into the left and right channels with its patch's gain and
//! pan, multiplies by the master gain and passes the stereo mix through a linked look-ahead
//! limiter (so the output lags the events by about 2 ms). Neither allocates, locks, does I/O or
//! panics, and rendering is deterministic for a given event list, sample rate and configuration.

mod config;
mod engine;
mod kernel_switch;

pub use config::{InvalidSynthConfig, MAX_SAMPLE_RATE, MIN_SAMPLE_RATE, NoteSpec, SynthConfig, note_events};
pub use engine::Synth;
pub use kernel_switch::BUILD_ROWS_PER_RENDER;
