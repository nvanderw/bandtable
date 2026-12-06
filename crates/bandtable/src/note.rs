//! What a voice is given to play a note, and a note that waits for the voice it stole.

use crate::event_queue::NoteKey;
use crate::mono::Held;
use crate::patch::{PatchId, PatchTable};
use crate::unison::HIGHEST_COPY_RATIO;
use crate::voice_pool::VoicePool;
use crate::wavetable::Wavetables;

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

impl NoteParams {
    /// The parameters of a note on `patch` with `copies` unison copies, or `None` when its
    /// frequency has no table (a note at or past Nyquist is silent, and so is a copy of a unison
    /// that would be).
    ///
    /// Both tables are chosen now and the voice picks when the note starts, which for a stolen
    /// voice is after its fade-out, when the patch's copy count may have changed: a note with
    /// copies uses the table for its highest copy, so detune never pushes a harmonic past Nyquist.
    pub(crate) fn plan(
        tables: &Wavetables,
        (sample_rate, seed): (f32, u32),
        note: Held,
        (patch, copies): (PatchId, u8),
    ) -> Option<Self> {
        if !(note.frequency_hz.is_finite() && note.frequency_hz > 0.0) {
            return None;
        }
        let plain = tables.table_index_for(note.frequency_hz, sample_rate);
        let reach = tables.table_index_for(note.frequency_hz * HIGHEST_COPY_RATIO, sample_rate);
        let table_index = plain.filter(|_| copies < 2 || reach.is_some())?;
        Some(Self {
            key: note.key,
            table_index,
            reach_table_index: reach,
            frequency_hz: note.frequency_hz,
            velocity: note.velocity.clamp(0.0, 1.0),
            patch,
            seed,
        })
    }
}

/// Gives a note a voice of the pool, unless its frequency has no table. `context` is the wavetables,
/// the sample rate and the noise seed.
pub(crate) fn start_note(
    pool: &mut VoicePool,
    patches: &PatchTable,
    (tables, sample_rate, seed): (&Wavetables, f32, u32),
    (note, patch): (Held, PatchId),
) {
    let copies = patches.get(patch).voice.unison.copies;
    if let Some(params) = NoteParams::plan(tables, (sample_rate, seed), note, (patch, copies)) {
        pool.note_on(params, patches);
    }
}

/// A note waiting for the voice it stole to finish fading out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pending {
    pub(crate) params: NoteParams,
    pub(crate) age: u64,
    pub(crate) released: bool,
}
