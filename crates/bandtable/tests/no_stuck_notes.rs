//! No stuck notes (plans/synth-polish.md, P.1): whatever notes are played, on whatever patches and
//! however few voices, once every note has ended and its release has run the synth holds no voice
//! and is silent. A second property changes settings while the notes sound, as the editor does.

#[cfg(test)]
mod tests {
    use mt_proptest::{Config, Source};
    use mt_synth::{NoteKey, NoteSpec, PATCH_PARAMS, PRESETS, Patch, PatchId, Synth, SynthConfig, note_events};

    /// A low rate keeps the properties fast in a debug build; what they check does not depend on it.
    const RATE: f32 = 8_000.0;
    const BLOCK: usize = 128;
    /// Frames in a millisecond.
    const FRAMES_PER_MS: u64 = 8;
    /// Long enough for the longest release of any preset to finish: six seconds.
    const SETTLE_FRAMES: usize = 48_000;
    /// The last blocks, about a tenth of a second, are listened to for any sound that remains.
    const TAIL_BLOCKS: usize = 7;

    /// One note: where it starts and how long it lasts (milliseconds), its pitch in tenths of a hertz, its
    /// patch (an index into the presets) and its loudness in percent.
    type Note = (u32, u32, u16, usize, u8);

    /// A change of one setting made while notes sound: when (milliseconds), which patch, which setting (an
    /// index into the table) and where in its range (percent).
    type Edit = (u32, usize, usize, u8);

    #[derive(Debug)]
    struct Scenario {
        voices: usize,
        notes: Vec<Note>,
        edits: Vec<Edit>,
    }

    fn patch_id(index: usize) -> PatchId {
        PatchId::new(u32::try_from(index).unwrap()).unwrap()
    }

    fn synth(voices: usize) -> Synth {
        let mut synth = Synth::new(
            SynthConfig {
                voices,
                queue_capacity: 512,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap();
        for (index, preset) in PRESETS.iter().enumerate() {
            synth.set_patch(patch_id(index), Patch::with_voice(preset.voice)).unwrap();
        }
        synth.finish_builds();
        synth
    }

    fn frames_of(milliseconds: u32) -> u64 {
        u64::from(milliseconds).saturating_mul(FRAMES_PER_MS)
    }

    /// Moves one setting of one patch to `percent` of its range, as the editor does.
    fn edit(synth: &mut Synth, (which, setting, percent): (usize, usize, u8)) {
        let id = patch_id(which);
        if setting == PATCH_PARAMS.len() {
            // Choosing a preset: a whole new voice at once, whatever the notes were doing.
            let preset = &PRESETS[usize::from(percent).rem_euclid(PRESETS.len())];
            synth.set_patch(id, Patch::with_voice(preset.voice)).unwrap();
            return;
        }
        let spec = &PATCH_PARAMS[setting.rem_euclid(PATCH_PARAMS.len())];
        // The delay and chorus sends feed an echo tail that is the effect's, not a voice's, to end.
        if spec.key.ends_with("_send") {
            return;
        }
        let value = spec.min + (spec.max - spec.min) * f32::from(percent) / 100.0;
        // A choice or a count takes whole values only: the editor never sends another.
        let current = synth.patch(id);
        let Ok(changed) = current.with(spec.id, value).or_else(|_| current.with(spec.id, value.round())) else {
            return;
        };
        synth.set_patch(id, changed).unwrap();
    }

    /// Schedules every note of the scenario; the frame the last one ends on.
    fn schedule(synth: &mut Synth, notes: &[Note]) -> u64 {
        let mut last_end = 0;
        for (index, (start, duration, tenths, preset, velocity)) in notes.iter().enumerate() {
            let spec = NoteSpec {
                key: NoteKey(u32::try_from(index).unwrap()),
                frequency_hz: f32::from(*tenths) / 10.0,
                velocity: f32::from(*velocity) / 100.0,
                patch: patch_id(*preset),
            };
            let (on, off) = (frames_of(*start), frames_of(start.saturating_add(*duration)));
            last_end = last_end.max(off);
            synth.schedule_pair(note_events(spec, on, off)).unwrap();
        }
        last_end
    }

    /// Applies the edits due by `now` (a frame), in time order; `next` counts those applied.
    fn apply_due(synth: &mut Synth, edits: &[Edit], (next, now): (&mut usize, u64)) {
        while let Some(&(at, which, setting, percent)) = edits.get(*next).filter(|due| frames_of(due.0) <= now) {
            let _ = at;
            edit(synth, (which, setting, percent));
            *next = next.saturating_add(1);
        }
    }

    /// Plays the scenario to the end and a settle time after it: the loudest sample of the last tenth of
    /// a second, and the voices still holding a note.
    fn play(scenario: &Scenario) -> (f32, usize) {
        let mut synth = synth(scenario.voices);
        let last_end = schedule(&mut synth, &scenario.notes);
        let blocks = usize::try_from(last_end)
            .unwrap()
            .saturating_add(SETTLE_FRAMES)
            .div_euclid(BLOCK);
        let mut edits = scenario.edits.clone();
        edits.sort_unstable();
        let (mut left, mut right) = (vec![0.0_f32; BLOCK], vec![0.0_f32; BLOCK]);
        let (mut tail, mut applied) = (0.0_f32, 0);
        for block in 0..blocks {
            // Edits happen between render calls, as the page's messages do.
            let now = u64::try_from(block).unwrap().saturating_mul(u64::try_from(BLOCK).unwrap());
            apply_due(&mut synth, &edits, (&mut applied, now));
            synth.render(&mut left, &mut right);
            if block >= blocks.saturating_sub(TAIL_BLOCKS) {
                tail = left.iter().chain(&right).fold(tail, |peak, sample| peak.max(sample.abs()));
            }
        }
        (tail, synth.active_voices())
    }

    fn note(s: &mut Source) -> Note {
        // Starts within three seconds; lasts from nothing to a second and a half.
        let duration = if s.bool() {
            u32::from(s.u8())
        } else {
            u32::try_from(s.below(1_500)).unwrap()
        };
        (
            u32::try_from(s.below(3_000)).unwrap(),
            duration,
            // From 20 Hz to 3.5 kHz, under the Nyquist of the low rate.
            u16::try_from(s.below(34_800)).unwrap().saturating_add(200),
            s.usize_in(0, 3),
            u8::try_from(s.usize_in(1, 100)).unwrap(),
        )
    }

    fn edit_of(s: &mut Source) -> Edit {
        (
            u32::try_from(s.below(4_000)).unwrap(),
            s.usize_in(0, 3),
            s.usize_in(0, PATCH_PARAMS.len().saturating_sub(1)),
            u8::try_from(s.usize_in(0, 100)).unwrap(),
        )
    }

    /// Choosing a preset for a patch.
    fn preset_choice(s: &mut Source) -> Edit {
        (
            u32::try_from(s.below(4_000)).unwrap(),
            s.usize_in(0, 3),
            PATCH_PARAMS.len(),
            u8::try_from(s.usize_in(0, 100)).unwrap(),
        )
    }

    /// The usual configuration, but with few cases in a debug build (each case renders seconds of
    /// audio); release builds and `MT_PROP_CASES` run the full count.
    fn config() -> Config {
        let usual = Config::for_crate(env!("CARGO_MANIFEST_DIR"));
        if cfg!(debug_assertions) && std::env::var_os("MT_PROP_CASES").is_none() {
            return Config { cases: 24, ..usual };
        }
        usual
    }

    fn nothing_is_left(scenario: &Scenario) -> bool {
        let (tail, held) = play(scenario);
        tail < 1.0e-4 && held == 0
    }

    #[test]
    fn once_every_note_has_ended_and_released_nothing_sounds_and_no_voice_is_held() {
        mt_proptest::check_with(
            &config(),
            "no_stuck_notes",
            |source| Scenario {
                voices: source.usize_in(1, 8),
                notes: source.vec_of(1, 30, note),
                edits: Vec::new(),
            },
            nothing_is_left,
        );
    }

    #[test]
    fn the_same_holds_when_presets_are_chosen_while_notes_sound() {
        mt_proptest::check_with(
            &config(),
            "no_stuck_notes_with_preset_choices",
            |source| Scenario {
                voices: source.usize_in(1, 8),
                notes: source.vec_of(1, 20, note),
                edits: source.vec_of(1, 12, preset_choice),
            },
            nothing_is_left,
        );
    }

    #[test]
    fn the_same_holds_when_settings_are_edited_while_notes_sound() {
        mt_proptest::check_with(
            &config(),
            "no_stuck_notes_with_edits",
            |source| Scenario {
                voices: source.usize_in(1, 8),
                notes: source.vec_of(1, 20, note),
                edits: source.vec_of(1, 120, edit_of),
            },
            nothing_is_left,
        );
    }
}
