//! Voice allocation, release and stealing.
//!
//! A note-on takes a free voice if there is one. Otherwise it steals: released voices first (the
//! oldest of them), and if none is released, the oldest voice. A voice that is stolen while still
//! sounding fades out over a few milliseconds before the new note starts (no click). A note-off
//! releases the *oldest* sounding note with that key, so a repeated key is released in order.

use alloc::vec::Vec;

use crate::event_queue::NoteKey;
use crate::patch::{PatchId, PatchTable};
use crate::voice::{NoteParams, Voice};
use crate::wavetable::TableSet;

/// What a voice holds, for observation and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// The note's key.
    pub key: NoteKey,
    /// Whether the note has been released and is fading out.
    pub released: bool,
    /// When the note was started, in note-on order.
    pub age: u64,
}

/// Where a note-on went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allocation {
    /// The voice that took the note.
    pub slot: usize,
    /// The key of a still-sounding note that was cut off to make room, if any. A voice that was
    /// already released is not a lost note.
    pub stolen: Option<NoteKey>,
}

/// The voice holding a mono patch's note.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Sounding {
    pub(crate) slot: usize,
    pub(crate) key: NoteKey,
    /// Whether the note waits for the voice it stole to fade out, and so has not started.
    pub(crate) waiting: bool,
}

/// A fixed set of voices. Allocated once; nothing here allocates afterwards.
#[derive(Debug)]
pub struct VoicePool {
    voices: Vec<Voice>,
    next_age: u64,
}

impl VoicePool {
    /// `count` free voices. This allocates.
    #[must_use]
    pub fn new(count: usize, sample_rate: f32) -> Self {
        let voices = (0..count).map(|_| Voice::new(sample_rate)).collect();
        Self { voices, next_age: 0 }
    }

    /// The number of voices.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.voices.len()
    }

    /// `true` for a pool with no voices (every note-on is lost).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }

    /// What voice `index` holds, or `None` if it is free.
    #[must_use]
    pub fn slot(&self, index: usize) -> Option<Slot> {
        let voice = self.voices.get(index)?;
        voice.key().map(|key| Slot {
            key,
            released: voice.is_released(),
            age: voice.age(),
        })
    }

    /// The number of voices holding a note.
    #[must_use]
    pub fn active(&self) -> usize {
        self.voices.iter().filter(|voice| !voice.is_free()).count()
    }

    /// Starts a note. `None` only if the pool has no voices.
    pub(crate) fn note_on(&mut self, params: NoteParams, patches: &PatchTable) -> Option<Allocation> {
        let age = self.next_age;
        self.next_age = self.next_age.wrapping_add(1);
        if let Some(slot) = self.voices.iter().position(Voice::is_free) {
            self.voices.get_mut(slot)?.start(params, age, patches);
            return Some(Allocation { slot, stolen: None });
        }
        let slot = self.victim()?;
        let voice = self.voices.get_mut(slot)?;
        let stolen = voice.key().filter(|_| !voice.is_released());
        voice.steal(params, age, patches);
        Some(Allocation { slot, stolen })
    }

    /// The voice to steal: the oldest released one, or else the oldest.
    fn victim(&self) -> Option<usize> {
        let oldest = |only_released: bool| {
            self.voices
                .iter()
                .enumerate()
                .filter(|(_, voice)| voice.is_released() || !only_released)
                .min_by_key(|(_, voice)| voice.age())
                .map(|(index, _)| index)
        };
        oldest(true).or_else(|| oldest(false))
    }

    /// Releases the oldest sounding note with `key`. `false` if there is none.
    pub fn note_off(&mut self, key: NoteKey) -> bool {
        let target = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, voice)| voice.key() == Some(key) && !voice.is_released())
            .min_by_key(|(_, voice)| voice.age())
            .map(|(index, _)| index);
        let Some(voice) = target.and_then(|index| self.voices.get_mut(index)) else {
            return false;
        };
        voice.release();
        true
    }

    /// The voice holding a note of `patch` that is not released: the one a mono patch moves. A voice
    /// that was stolen for the patch counts while the note it took waits for the old one to fade out,
    /// so a note-off in that time still finds it.
    pub(crate) fn sounding(&self, patch: PatchId) -> Option<Sounding> {
        self.voices
            .iter()
            .enumerate()
            .find(|(_, voice)| voice.waiting_patch().unwrap_or_else(|| voice.patch()) == patch && !voice.is_released())
            .and_then(|(slot, voice)| {
                voice.key().map(|key| Sounding {
                    slot,
                    key,
                    waiting: voice.waiting_patch().is_some(),
                })
            })
    }

    /// Moves the voice in `slot` to a legato note.
    pub(crate) fn retarget(&mut self, slot: usize, key: NoteKey, frequency_hz: f32, glide_seconds: Option<f32>) {
        if let Some(voice) = self.voices.get_mut(slot) {
            voice.retarget(key, frequency_hz, glide_seconds);
        }
    }

    /// Puts `params` in place of the note waiting on the stolen voice in `slot`: nothing of that note
    /// has sounded, so the voice is simply stolen again for the new one, keeping its age. The fade
    /// carries on from where it is.
    pub(crate) fn replace_pending(&mut self, slot: usize, params: NoteParams, patches: &PatchTable) {
        if let Some(voice) = self.voices.get_mut(slot) {
            voice.steal(params, voice.age(), patches);
        }
    }

    /// Releases the note in `slot`.
    pub(crate) fn release_slot(&mut self, slot: usize) {
        if let Some(voice) = self.voices.get_mut(slot) {
            voice.release();
        }
    }

    /// Releases every note.
    pub fn all_off(&mut self) {
        for voice in self
            .voices
            .iter_mut()
            .filter(|voice| !voice.is_free() && !voice.is_released())
        {
            voice.release();
        }
    }

    /// Stops every voice at once.
    pub fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.reset();
        }
    }

    /// Renders each voice that holds a note into `scratch`, its left and right samples (both
    /// cleared first), and hands them to `mix` with the voice's patch, so the caller can place
    /// the voice in the stereo mix.
    pub(crate) fn render_each(
        &mut self,
        (left, right): (&mut [f32], &mut [f32]),
        (tables, patches): (TableSet<'_>, &PatchTable),
        mut mix: impl FnMut(PatchId, (&[f32], &[f32])),
    ) {
        for voice in self.voices.iter_mut().filter(|voice| !voice.is_free()) {
            left.fill(0.0);
            right.fill(0.0);
            // The patch before rendering: a stolen voice's fade-out keeps its old placement.
            let patch = voice.patch();
            voice.render_add((&mut *left, &mut *right), tables, patches);
            mix(patch, (&*left, &*right));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::Patch;
    use crate::wavetable::Wavetables;

    const RATE: f32 = 8000.0;

    fn pool(count: usize) -> (VoicePool, Wavetables) {
        (VoicePool::new(count, RATE), Wavetables::default())
    }

    fn params(key: u32, tables: &Wavetables) -> NoteParams {
        NoteParams {
            key: NoteKey(key),
            table_index: tables.table_index_for(440.0, RATE).unwrap(),
            reach_table_index: tables.table_index_for(440.0 * 1.03, RATE),
            seed: 1,
            frequency_hz: 440.0,
            velocity: 0.8,
            patch: PatchId::FIRST,
        }
    }

    /// `note_on` with the default patches, which is all the allocation tests need.
    trait On {
        fn on(&mut self, params: NoteParams) -> Option<Allocation>;
    }

    impl On for VoicePool {
        fn on(&mut self, params: NoteParams) -> Option<Allocation> {
            self.note_on(params, &PatchTable::new(Patch::default()))
        }
    }

    #[test]
    fn notes_take_free_voices_in_order_and_unisons_are_kept() {
        let (mut pool, tables) = pool(4);
        for key in [7, 7, 7] {
            pool.on(params(key, &tables));
        }
        assert_eq!(pool.active(), 3);
        let keys: Vec<_> = (0..3).map(|index| pool.slot(index).unwrap().key).collect();
        assert_eq!(keys, vec![NoteKey(7); 3]);
        assert_eq!(pool.slot(3), None);
    }

    #[test]
    fn a_full_pool_steals_the_oldest_and_reports_it() {
        let (mut pool, tables) = pool(3);
        for key in 1..=3 {
            pool.on(params(key, &tables));
        }
        let allocation = pool.on(params(4, &tables)).unwrap();
        assert_eq!(
            allocation,
            Allocation {
                slot: 0,
                stolen: Some(NoteKey(1))
            }
        );
        assert_eq!(pool.slot(0).unwrap().key, NoteKey(4));
    }

    #[test]
    fn released_voices_are_stolen_before_sounding_ones_and_are_not_lost_notes() {
        let (mut pool, tables) = pool(3);
        for key in 1..=3 {
            pool.on(params(key, &tables));
        }
        assert!(pool.note_off(NoteKey(2)));
        let allocation = pool.on(params(4, &tables)).unwrap();
        assert_eq!(allocation, Allocation { slot: 1, stolen: None });
    }

    #[test]
    fn note_off_releases_the_oldest_sounding_note_of_a_key() {
        let (mut pool, tables) = pool(4);
        pool.on(params(5, &tables));
        pool.on(params(5, &tables));
        assert!(pool.note_off(NoteKey(5)));
        assert!(pool.slot(0).unwrap().released);
        assert!(!pool.slot(1).unwrap().released);
        assert!(pool.note_off(NoteKey(5)));
        assert!(!pool.note_off(NoteKey(5)));
        assert!(!pool.note_off(NoteKey(99)));
    }

    #[test]
    fn an_empty_pool_loses_the_note_without_panicking() {
        let (mut pool, tables) = pool(0);
        assert!(pool.is_empty());
        assert_eq!(pool.on(params(1, &tables)), None);
        assert!(!pool.note_off(NoteKey(1)));
    }

    type ModelSlot = Option<(u32, bool, u64)>;

    /// The reference model: a slot is free, or holds `(key, released, age)`.
    struct Model {
        slots: Vec<ModelSlot>,
        next_age: u64,
    }

    impl Model {
        fn note_on(&mut self, key: u32) -> Option<u32> {
            let age = self.next_age;
            self.next_age = self.next_age.wrapping_add(1);
            if let Some(free) = self.slots.iter().position(Option::is_none) {
                self.slots[free] = Some((key, false, age));
                return None;
            }
            let victim = self.oldest(true).or_else(|| self.oldest(false)).unwrap();
            let (old_key, was_released, _) = self.slots[victim].unwrap();
            self.slots[victim] = Some((key, false, age));
            (!was_released).then_some(old_key)
        }

        fn oldest(&self, released_only: bool) -> Option<usize> {
            self.slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.is_some_and(|(_, released, _)| released || !released_only))
                .min_by_key(|(_, slot)| slot.map(|(_, _, age)| age))
                .map(|(index, _)| index)
        }

        fn note_off(&mut self, key: u32) -> bool {
            let target = self
                .slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.is_some_and(|(k, released, _)| k == key && !released))
                .min_by_key(|(_, slot)| slot.map(|(_, _, age)| age))
                .map(|(index, _)| index);
            match target {
                Some(index) => {
                    self.slots[index].as_mut().unwrap().1 = true;
                    true
                }
                None => false,
            }
        }

        fn all_off(&mut self) {
            for slot in self.slots.iter_mut().flatten() {
                slot.1 = true;
            }
        }
    }

    #[test]
    fn random_sequences_agree_with_the_reference_model() {
        // Built once for the property, not once per case: the tables are immutable.
        let tables = Wavetables::default();
        bandtable_proptest::check!(
            "synth_voice_pool_model",
            |source| {
                let voices = source.usize_in(1, 5);
                // Few distinct keys, so unisons and repeated keys are common.
                let ops = source.vec_of(0, 80, |s| (s.usize_in(0, 6), u32::try_from(s.usize_in(0, 3)).unwrap_or(0)));
                (voices, ops)
            },
            |(voices, ops)| agrees_with_model(&tables, *voices, ops)
        );
    }

    /// Applies one operation to the pool and the model; `true` if their answers agree.
    fn step(pool: &mut VoicePool, model: &mut Model, tables: &Wavetables, op: usize, key: u32) -> bool {
        match op {
            0..=3 => {
                // Only a note that is cut off while still sounding is reported lost.
                let allocation = pool.on(params(key, tables)).unwrap();
                allocation.stolen.map(|stolen| stolen.0) == model.note_on(key)
            }
            4 | 5 => pool.note_off(NoteKey(key)) == model.note_off(key),
            _ => {
                pool.all_off();
                model.all_off();
                true
            }
        }
    }

    fn agrees_with_model(tables: &Wavetables, voices: usize, ops: &[(usize, u32)]) -> bool {
        let mut pool = VoicePool::new(voices, RATE);
        let mut model = Model {
            slots: vec![None; voices],
            next_age: 0,
        };
        ops.iter().all(|&(op, key)| {
            let answers_agree = step(&mut pool, &mut model, tables, op, key);
            let observed: Vec<ModelSlot> = (0..voices)
                .map(|i| pool.slot(i).map(|s| (s.key.0, s.released, s.age)))
                .collect();
            answers_agree && observed == model.slots
        })
    }
}
