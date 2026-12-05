//! What a voice is given to play a note, and a note that waits for the voice it stole.

use crate::event_queue::NoteKey;
use crate::patch::PatchId;

/// What a voice needs to start a note.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoteParams {
    pub(crate) key: NoteKey,
    /// The table for the note's own frequency.
    pub(crate) table_index: usize,
    /// The table for the note's highest copy, used when the note has a unison when it starts.
    pub(crate) reach_table_index: Option<usize>,
    pub(crate) frequency_hz: f32,
    pub(crate) velocity: f32,
    pub(crate) patch: PatchId,
    /// The synth's noise seed, which the note's own generator is made from.
    pub(crate) seed: u32,
}

/// A note waiting for the voice it stole to finish fading out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pending {
    pub(crate) params: NoteParams,
    pub(crate) age: u64,
    pub(crate) released: bool,
}
