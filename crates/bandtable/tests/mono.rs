//! Mono and legato patches through the whole synth (plans/archive/synth-sounds.md, S.7): touching notes are
//! legato and do not start again, a rest starts a new note, a chord in one voice plays its top note,
//! releasing the sounding note returns to the one held before it, and a legato glide arrives on time.

#[cfg(test)]
mod tests {
    use bandtable::{
        AdsrConfig, Curve, EventKind, NoteKey, PATCH_PARAMS, PatchId, Slot, Synth, SynthConfig, SynthEvent, VoiceConfig,
    };

    const RATE: f32 = 48_000.0;

    fn setting(key: &str) -> u32 {
        PATCH_PARAMS.iter().find(|spec| spec.key == key).unwrap().id
    }

    /// A steady sine with an instant attack.
    fn sine_voice() -> VoiceConfig {
        let gate = AdsrConfig {
            curve: Curve::Linear,
            attack_seconds: 0.001,
            decay_seconds: 0.001,
            sustain: 1.0,
            release_seconds: 0.005,
        };
        VoiceConfig {
            morph: 0.0,
            ..VoiceConfig::plain(gate)
        }
    }

    /// A synth whose first patch has this voice mode (0 poly, 1 mono, 2 legato) and glide time.
    fn synth(mode: f32, glide_seconds: f32) -> Synth {
        let mut synth = Synth::new(
            SynthConfig {
                voices: 4,
                queue_capacity: 64,
                voice: sine_voice(),
                master_gain: 0.2,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap();
        let patch = synth
            .patch(PatchId::FIRST)
            .with(setting("voice_mode"), mode)
            .unwrap()
            .with(setting("glide"), glide_seconds)
            .unwrap();
        synth.set_patch(PatchId::FIRST, patch).unwrap();
        synth.clear();
        synth
    }

    fn on(frame: u64, key: u32, frequency_hz: f32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOn {
                key: NoteKey(key),
                frequency_hz,
                velocity: 1.0,
                patch: PatchId::FIRST,
            },
        }
    }

    fn off(frame: u64, key: u32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOff { key: NoteKey(key) },
        }
    }

    fn play(synth: &mut Synth, events: &[SynthEvent], frames: usize) -> Vec<f32> {
        for event in events {
            synth.schedule(*event).unwrap();
        }
        let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
        for (block_left, block_right) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
            synth.render(block_left, block_right);
        }
        left
    }

    /// The slots that hold a note that is not released.
    fn sounding(synth: &Synth) -> Vec<Slot> {
        (0..synth.pool().len())
            .filter_map(|index| synth.pool().slot(index))
            .filter(|slot| !slot.released)
            .collect()
    }

    #[test]
    fn touching_notes_are_legato_and_the_voice_is_not_started_again() {
        let mut synth = synth(1.0, 0.08);
        play(&mut synth, &[on(0, 1, 220.0), off(2_000, 1), on(2_000, 2, 330.0)], 2_500);
        let held = sounding(&synth);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].key, NoteKey(2));
        // The note that sounds is the first one's voice: its age is the first note's.
        assert_eq!(held[0].age, 0);
        assert_eq!(synth.pool().active(), 1);
    }

    #[test]
    fn a_rest_starts_a_new_note() {
        let mut synth = synth(1.0, 0.08);
        play(&mut synth, &[on(0, 1, 220.0), off(1_000, 1), on(3_000, 2, 330.0)], 3_500);
        let held = sounding(&synth);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].key, NoteKey(2));
        assert!(held[0].age > 0, "a rest retriggers: {held:?}");
    }

    #[test]
    fn a_chord_in_one_voice_plays_its_highest_note() {
        let mut synth = synth(1.0, 0.08);
        play(&mut synth, &[on(0, 1, 220.0), on(0, 2, 440.0), on(0, 3, 330.0)], 500);
        let held = sounding(&synth);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].key, NoteKey(2));
        assert_eq!(synth.pool().active(), 1);
    }

    #[test]
    fn releasing_the_sounding_note_returns_to_the_one_held_before_it() {
        let mut synth = synth(1.0, 0.08);
        play(&mut synth, &[on(0, 1, 220.0), on(1_000, 2, 330.0), off(2_000, 2)], 2_500);
        let held = sounding(&synth);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].key, NoteKey(1));
        // Releasing the last one held ends the note.
        play(&mut synth, &[off(2_600, 1)], 2_000);
        assert_eq!(sounding(&synth), []);
    }

    /// The up-going zero crossings in each window of `window` samples.
    fn crossings(samples: &[f32], window: usize) -> Vec<usize> {
        samples
            .chunks(window)
            .map(|chunk| chunk.windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count())
            .collect()
    }

    #[test]
    fn a_legato_glide_rises_steadily_and_arrives_in_its_time() {
        let mut synth = synth(2.0, 0.1);
        // 200 Hz for 0.1 s, then 400 Hz over the next 0.1 s (4,800 samples), then 0.1 s more.
        let samples = play(&mut synth, &[on(0, 1, 200.0), on(4_800, 2, 400.0)], 14_400);
        let counts = crossings(&samples[960..], 960);
        // A window of 20 ms holds four cycles at 200 Hz and eight at 400 Hz.
        assert!((3..=5).contains(&counts[0]), "{counts:?}");
        assert!(counts.windows(2).all(|pair| pair[1] + 1 >= pair[0]), "monotone: {counts:?}");
        assert!((7..=9).contains(counts.last().unwrap()), "{counts:?}");
        assert!(
            counts.iter().any(|count| (5..=7).contains(count)),
            "it passes through the middle: {counts:?}"
        );
    }

    #[test]
    fn a_note_that_is_no_frequency_is_never_held() {
        let mut synth = synth(2.0, 0.05);
        let samples = play(
            &mut synth,
            &[on(0, 1, 0.0), on(100, 2, f32::NAN), on(200, 3, 30_000.0)],
            2_000,
        );
        assert_eq!(sounding(&synth), []);
        assert!(samples.iter().all(|sample| *sample == 0.0));
        // A real note after them still plays, and its legato glide is finite.
        let later = play(&mut synth, &[on(2_100, 4, 220.0), on(2_900, 5, 0.0)], 2_000);
        assert!(later.iter().all(|sample| sample.is_finite()));
        assert_eq!(sounding(&synth).len(), 1);
    }

    /// A synth of `voices` voices whose first patch is mono and whose second is poly.
    fn mono_and_poly(voices: usize) -> Synth {
        let mut synth = Synth::new(
            SynthConfig {
                voices,
                queue_capacity: 64,
                voice: sine_voice(),
                master_gain: 0.2,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap();
        let mono = synth.patch(PatchId::FIRST).with(setting("voice_mode"), 1.0).unwrap();
        synth.set_patch(PatchId::FIRST, mono).unwrap();
        synth
    }

    /// A note of 330 Hz on the second, poly, patch.
    fn poly_on(frame: u64, key: u32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOn {
                key: NoteKey(key),
                frequency_hz: 330.0,
                velocity: 1.0,
                patch: PatchId::new(1).unwrap(),
            },
        }
    }

    #[test]
    fn a_mono_voice_that_a_note_of_another_patch_is_stealing_is_left_alone() {
        // One voice: a note on patch 1 steals the mono patch 0's voice.
        let mut synth = mono_and_poly(1);
        // The mono note ends at the frame the thief's fade is still running, then the thief plays on.
        play(&mut synth, &[on(0, 1, 220.0), poly_on(1_000, 9), off(1_030, 1)], 1_200);
        let held = sounding(&synth);
        assert_eq!(held.len(), 1, "{held:?}");
        assert_eq!(held[0].key, NoteKey(9), "the thief's note was not released with the mono one");
    }

    #[test]
    fn a_mono_note_that_ends_while_the_voice_it_stole_fades_out_is_released() {
        // Found by `cargo xtask soak`: the note started after the fade with nothing left to end it.
        let mut synth = mono_and_poly(1);
        play(&mut synth, &[poly_on(0, 9), on(1_000, 1, 220.0), off(1_008, 1)], 1_200);
        let samples = play(&mut synth, &[], 48_000);
        assert_eq!(synth.pool().active(), 0, "{:?}", synth.pool().slot(0));
        assert!(samples[samples.len() - 1_000..].iter().all(|sample| sample.abs() < 1e-6));
    }

    #[test]
    fn a_legato_note_while_the_voice_it_stole_fades_out_takes_the_waiting_note_s_place() {
        // Two voices, both taken by poly notes: the first mono note steals the older one.
        let mut synth = mono_and_poly(2);
        // The second mono note comes before the first has begun: it starts in its place, at its own pitch,
        // and does not take the other voice too.
        let samples = play(
            &mut synth,
            &[poly_on(0, 9), poly_on(500, 8), on(1_000, 1, 200.0), on(1_010, 2, 400.0)],
            4_800,
        );
        let mono: Vec<Slot> = sounding(&synth).into_iter().filter(|slot| slot.key != NoteKey(8)).collect();
        assert_eq!(mono.len(), 1, "{mono:?}");
        assert_eq!(mono[0].key, NoteKey(2));
        assert!((7..=9).contains(&crossings(&samples[3_840..], 960)[0]), "not at 400 Hz");
        play(&mut synth, &[off(4_900, 1), off(4_900, 2), off(4_900, 8)], 48_000);
        assert_eq!(synth.pool().active(), 0);
    }

    #[test]
    fn a_note_held_when_its_patch_is_switched_from_mono_to_poly_still_ends_with_its_note_off() {
        // The editor's Voices choice changed while the note was held used to leave its voice sounding forever.
        let mut synth = synth(1.0, 0.08);
        play(&mut synth, &[on(0, 1, 220.0)], 1_000);
        let poly = synth.patch(PatchId::FIRST).with(setting("voice_mode"), 0.0).unwrap();
        synth.set_patch(PatchId::FIRST, poly).unwrap();
        let samples = play(&mut synth, &[off(1_100, 1)], 48_000);
        assert!(sounding(&synth).is_empty(), "{:?}", sounding(&synth));
        assert!(
            samples[samples.len() - 1_000..].iter().all(|sample| sample.abs() < 1e-6),
            "still sounding"
        );
        assert_eq!(synth.pool().active(), 0);
    }

    #[test]
    fn a_mono_note_changes_pitch_at_once() {
        let mut synth = synth(1.0, 0.1);
        let samples = play(&mut synth, &[on(0, 1, 200.0), on(4_800, 2, 400.0)], 9_600);
        let counts = crossings(&samples[960..], 960);
        // Windows after the change are at the new pitch at once, with no glide through the middle.
        assert!(
            counts[counts.len() - 4..].iter().all(|count| (7..=9).contains(count)),
            "{counts:?}"
        );
    }
}
