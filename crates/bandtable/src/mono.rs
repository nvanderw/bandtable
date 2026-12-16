//! Mono and legato patches: one note at a time, with last-note priority.
//!
//! A patch in a mono mode does not give its notes voices as they come. Its note-ons and note-offs
//! only change a stack of the notes held (`STACK_CAPACITY`, the oldest forgotten beyond that), and
//! after every event of a frame has been applied the patch is settled: the newest note still held
//! sounds. A note-on on the frame of the last note-off, or while a note is held, is legato: the
//! voice that sounds moves to the new pitch without starting its envelopes again. A rest, with
//! nothing held, releases the voice, and the next note starts one. Among notes that start on the
//! same frame the highest wins (a chord in one voice plays its top note).
//! Plans/archive/synth-sounds.md, decision 1.
//!
//! A note that stole its voice waits for the old note to fade out, and is the patch's voice all that
//! time: a rest then releases it and a legato note takes its place, so it never starts unowned.

use crate::event_queue::NoteKey;
use crate::note::{NoteParams, start_note};
use crate::patch::{PATCH_COUNT, PatchId, PatchTable};
use crate::voice_pool::{Sounding, VoicePool};
use crate::wavetable::Wavetables;

/// The most notes a mono patch remembers holding.
pub const STACK_CAPACITY: usize = 8;

/// How a patch gives notes to voices.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VoiceMode {
    /// Every note has its own voice.
    #[default]
    Poly,
    /// One note at a time; a legato note changes pitch at once.
    Mono,
    /// One note at a time; a legato note glides to its pitch.
    Legato,
}

impl VoiceMode {
    /// The mode a patch-table value names, read to the nearest whole number.
    #[must_use]
    pub const fn from_value(value: f32) -> Self {
        if value < 0.5 {
            Self::Poly
        } else if value < 1.5 {
            Self::Mono
        } else {
            Self::Legato
        }
    }

    /// Its value in the patch table.
    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::Poly => 0.0,
            Self::Mono => 1.0,
            Self::Legato => 2.0,
        }
    }
}

/// A note held down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    pub(crate) key: NoteKey,
    pub(crate) frequency_hz: f32,
    pub(crate) velocity: f32,
}

const NOTHING: Held = Held {
    key: NoteKey(0),
    frequency_hz: 0.0,
    velocity: 0.0,
};

/// The notes a mono patch holds, the newest last.
#[derive(Clone, Copy, Debug)]
struct Stack {
    notes: [Held; STACK_CAPACITY],
    len: usize,
    /// How many of the newest notes arrived since the patch was last settled.
    fresh: usize,
}

impl Stack {
    const fn new() -> Self {
        Self {
            notes: [NOTHING; STACK_CAPACITY],
            len: 0,
            fresh: 0,
        }
    }

    fn push(&mut self, held: Held) {
        if self.len == STACK_CAPACITY {
            // The oldest is forgotten.
            self.notes.rotate_left(1);
            self.len = self.len.saturating_sub(1);
        }
        if let Some(slot) = self.notes.get_mut(self.len) {
            *slot = held;
            self.len = self.len.saturating_add(1);
            self.fresh = self.fresh.saturating_add(1).min(self.len);
        }
    }

    /// Forgets the note with `key`; `false` if it was not held.
    fn remove(&mut self, key: NoteKey) -> bool {
        let Some(position) = self.notes.iter().take(self.len).position(|held| held.key == key) else {
            return false;
        };
        if let Some(tail) = self.notes.get_mut(position..self.len) {
            tail.rotate_left(1);
        }
        if position >= self.len.saturating_sub(self.fresh) {
            self.fresh = self.fresh.saturating_sub(1);
        }
        self.len = self.len.saturating_sub(1);
        true
    }

    /// Puts the highest of the notes that arrived since the last settle on top.
    fn settle_order(&mut self) {
        let start = self.len.saturating_sub(self.fresh);
        self.fresh = 0;
        let highest =
            self.notes
                .iter()
                .enumerate()
                .take(self.len)
                .skip(start)
                .fold(None::<(usize, f32)>, |best, (index, held)| match best {
                    Some((_, frequency)) if frequency >= held.frequency_hz => best,
                    _ => Some((index, held.frequency_hz)),
                });
        if let Some((index, _)) = highest
            && let Some(from) = self.notes.get_mut(index..self.len)
        {
            from.rotate_left(1);
        }
    }

    fn top(&self) -> Option<Held> {
        self.len.checked_sub(1).and_then(|last| self.notes.get(last)).copied()
    }
}

/// What settling a patch asks of the synth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    /// Start `note` on a voice of `patch`.
    Start { patch: PatchId, note: Held },
    /// Move the voice in `slot` to `note`, gliding over `glide_seconds` if there is a time.
    Retarget {
        slot: usize,
        note: Held,
        glide_seconds: Option<f32>,
    },
    /// Put `note` in place of the note of `patch` that waits on the stolen voice in `slot`.
    Replace { slot: usize, patch: PatchId, note: Held },
    /// Release the voice in `slot`.
    Release { slot: usize },
}

/// The held-note stacks of every patch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mono {
    stacks: [Stack; PATCH_COUNT],
    /// Bit `n` is set when patch `n` has had an event since it was settled.
    dirty: u16,
}

impl Mono {
    pub(crate) const fn new() -> Self {
        Self {
            stacks: [Stack::new(); PATCH_COUNT],
            dirty: 0,
        }
    }

    fn mark(&mut self, patch: usize) {
        if let Some(bit) = u32::try_from(patch).ok().and_then(|shift| 1_u16.checked_shl(shift)) {
            self.dirty |= bit;
        }
    }

    /// A note-on: a poly patch gives the note a voice, a mono patch only remembers it (it is
    /// settled after the frame's events).
    pub(crate) fn note_on(
        &mut self,
        pool: &mut VoicePool,
        patches: &PatchTable,
        context: (&Wavetables, f32, u32),
        (patch, held): (PatchId, Held),
    ) {
        let copies = patches.get(patch).voice.unison.copies;
        let (tables, sample_rate, seed) = context;
        // A note with no table (past Nyquist, not a frequency) is silent: a mono patch never holds it.
        let playable = NoteParams::plan(tables, (sample_rate, seed), held, (patch, copies)).is_some();
        if patches.get(patch).voice.mode == VoiceMode::Poly {
            start_note(pool, patches, context, (held, patch));
        } else if playable {
            self.push(patch, held);
        }
    }

    /// A note-off: ends the note of `key` on a mono patch's stack, or else its voice. A note that
    /// the stack still holds on a patch since switched to poly has no settle to release its voice
    /// (the patch's stack is dropped, not played), so its voice is released here.
    pub(crate) fn note_off(&mut self, pool: &mut VoicePool, patches: &PatchTable, key: NoteKey) {
        let Some(patch) = self.remove(key) else {
            pool.note_off(key);
            return;
        };
        let still_mono = PatchId::new(u32::try_from(patch).unwrap_or(u32::MAX))
            .is_some_and(|patch| patches.get(patch).voice.mode != VoiceMode::Poly);
        if !still_mono {
            pool.note_off(key);
        }
    }

    /// Releases every note.
    pub(crate) fn all_off(&mut self, pool: &mut VoicePool) {
        self.clear();
        pool.all_off();
    }

    fn push(&mut self, patch: PatchId, held: Held) {
        if let Some(stack) = self.stacks.get_mut(patch.index()) {
            stack.push(held);
            self.mark(patch.index());
        }
    }

    /// The patch whose stack was holding `key`, which is forgotten.
    fn remove(&mut self, key: NoteKey) -> Option<usize> {
        let found = self.stacks.iter_mut().position(|stack| stack.remove(key));
        if let Some(patch) = found {
            self.mark(patch);
        }
        found
    }

    /// Whether some patch had an event since it was settled.
    pub(crate) const fn is_dirty(&self) -> bool {
        self.dirty != 0
    }

    /// Forgets every held note.
    pub(crate) const fn clear(&mut self) {
        *self = Self::new();
    }

    /// Settles every patch that had an event: starts, moves or releases the voice of each.
    /// `context` is the wavetables, the sample rate and the noise seed a new note is made from.
    pub(crate) fn settle(&mut self, pool: &mut VoicePool, patches: &PatchTable, context: (&Wavetables, f32, u32)) {
        for action in self.plan(patches, pool).into_iter().flatten() {
            match action {
                Action::Start { patch, note } => start_note(pool, patches, context, (note, patch)),
                Action::Retarget {
                    slot,
                    note,
                    glide_seconds,
                } => pool.retarget(slot, note.key, note.frequency_hz, glide_seconds),
                Action::Replace { slot, patch, note } => replace(pool, patches, context, (slot, patch, note)),
                Action::Release { slot } => pool.release_slot(slot),
            }
        }
    }

    /// What settling every patch that had an event asks of the voices.
    fn plan(&mut self, patches: &PatchTable, pool: &VoicePool) -> [Option<Action>; PATCH_COUNT] {
        let mut actions = [None; PATCH_COUNT];
        if self.dirty == 0 {
            return actions;
        }
        for ((index, stack), action) in self.stacks.iter_mut().enumerate().zip(actions.iter_mut()) {
            let dirty = u32::try_from(index)
                .ok()
                .and_then(|shift| self.dirty.checked_shr(shift))
                .is_some_and(|bits| bits & 1 == 1);
            let Some(patch) = u32::try_from(index).ok().and_then(PatchId::new).filter(|_| dirty) else {
                continue;
            };
            let voice = patches.get(patch).voice;
            if voice.mode == VoiceMode::Poly {
                // The patch was switched back to poly: what it held is not its voices' to move.
                *stack = Stack::new();
                continue;
            }
            stack.settle_order();
            *action = match (stack.top(), pool.sounding(patch)) {
                (Some(note), None) => Some(Action::Start { patch, note }),
                (Some(note), Some(Sounding { slot, key, waiting })) if key != note.key => Some(if waiting {
                    Action::Replace { slot, patch, note }
                } else {
                    Action::Retarget {
                        slot,
                        note,
                        glide_seconds: (voice.mode == VoiceMode::Legato).then_some(voice.glide_seconds),
                    }
                }),
                (None, Some(Sounding { slot, .. })) => Some(Action::Release { slot }),
                _ => None,
            };
        }
        self.dirty = 0;
        actions
    }
}

/// Puts `note` in place of the note waiting on the stolen voice in `slot`. A note the patch can no
/// longer play (its unison grew past what the note's pitch allows since it was held) releases the
/// voice instead, as a rest would.
fn replace(pool: &mut VoicePool, patches: &PatchTable, context: (&Wavetables, f32, u32), note: (usize, PatchId, Held)) {
    let (tables, sample_rate, seed) = context;
    let (slot, patch, held) = note;
    let copies = patches.get(patch).voice.unison.copies;
    match NoteParams::plan(tables, (sample_rate, seed), held, (patch, copies)) {
        Some(params) => pool.replace_pending(slot, params, patches),
        None => pool.release_slot(slot),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(key: u32, frequency_hz: f32) -> Held {
        Held {
            key: NoteKey(key),
            frequency_hz,
            velocity: 1.0,
        }
    }

    #[test]
    fn the_newest_note_is_on_top_and_releasing_it_returns_to_the_one_before() {
        let mut stack = Stack::new();
        for (key, hz) in [(1, 200.0), (2, 300.0), (3, 250.0)] {
            stack.push(held(key, hz));
            stack.settle_order();
        }
        assert_eq!(stack.top().map(|note| note.key), Some(NoteKey(3)));
        assert!(stack.remove(NoteKey(3)));
        assert_eq!(stack.top().map(|note| note.key), Some(NoteKey(2)));
        assert!(!stack.remove(NoteKey(9)));
        assert!(stack.remove(NoteKey(1)));
        assert_eq!(stack.top().map(|note| note.key), Some(NoteKey(2)));
    }

    #[test]
    fn of_notes_that_arrive_together_the_highest_is_on_top() {
        let mut stack = Stack::new();
        stack.push(held(1, 200.0));
        stack.settle_order();
        for (key, hz) in [(2, 300.0), (3, 500.0), (4, 400.0)] {
            stack.push(held(key, hz));
        }
        stack.settle_order();
        assert_eq!(stack.top().map(|note| note.key), Some(NoteKey(3)));
        // The other two are still held, newest of them next.
        assert!(stack.remove(NoteKey(3)));
        assert_eq!(stack.top().map(|note| note.key), Some(NoteKey(4)));
    }

    #[test]
    fn the_stack_never_loses_a_held_note_but_the_oldest_past_its_capacity() {
        bandtable_proptest::check!(
            "mono_stack_holds",
            |source| source.vec_of(0, 40, |s| (s.usize_in(0, 12), s.bool())),
            |events| matches_model(events)
        );
    }

    /// Plays note-ons and note-offs (a key, and whether it goes on) on a stack and on a list that
    /// forgets its oldest past the capacity, and whether they hold the same notes.
    fn matches_model(events: &[(usize, bool)]) -> bool {
        let mut stack = Stack::new();
        let mut model: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
        for (key, on) in events {
            let key = u32::try_from(*key).unwrap_or(0);
            if *on && !model.contains(&key) {
                stack.push(held(key, 100.0 + f32::from(u8::try_from(key).unwrap_or(0))));
                stack.settle_order();
                hold(&mut model, key);
            } else if !*on && !forget(&mut model, &mut stack, key) {
                return false;
            }
        }
        stack.len == model.len() && stack.notes.iter().take(stack.len).all(|n| model.contains(&n.key.0))
    }

    /// The model holds `key`, newest last, forgetting its oldest past the capacity.
    fn hold(model: &mut alloc::vec::Vec<u32>, key: u32) {
        model.push(key);
        if model.len() > STACK_CAPACITY {
            model.remove(0);
        }
    }

    /// Forgets `key` in both; whether the two agreed on whether it was held.
    fn forget(model: &mut alloc::vec::Vec<u32>, stack: &mut Stack, key: u32) -> bool {
        let was = model.contains(&key);
        model.retain(|held| *held != key);
        stack.remove(NoteKey(key)) == was
    }
}
