//! Wave families through the whole synth (plans/archive/synth-sounds.md, S.6): a family a patch asks for
//! is built over the render calls and sounds as the classic shapes until it is; once built it is a
//! different, finite and bounded sound, survives a switch of kernel, and classic patches are
//! untouched.

#[cfg(test)]
mod tests {
    use bandtable::{
        EventKind, Kernel, NoteKey, PATCH_PARAMS, PatchId, Synth, SynthConfig, SynthEvent, VoiceConfig, WaveFamily,
    };

    const RATE: f32 = 48_000.0;

    fn setting(key: &str) -> u32 {
        PATCH_PARAMS.iter().find(|spec| spec.key == key).unwrap().id
    }

    fn synth() -> Synth {
        Synth::new(
            SynthConfig {
                voices: 2,
                queue_capacity: 16,
                voice: VoiceConfig {
                    morph: 3.0,
                    ..VoiceConfig::default()
                },
                master_gain: 0.2,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap()
    }

    /// Asks for `family` on the first patch.
    fn ask_for(synth: &mut Synth, family: WaveFamily) {
        let patch = synth
            .patch(PatchId::FIRST)
            .with(setting("wave_family"), family.value())
            .unwrap();
        synth.set_patch(PatchId::FIRST, patch).unwrap();
    }

    /// A note held for `frames`, rendered in blocks of 128.
    fn play(synth: &mut Synth, frames: usize) -> Vec<f32> {
        synth
            .schedule(SynthEvent {
                frame: 0,
                kind: EventKind::NoteOn {
                    key: NoteKey(1),
                    frequency_hz: 220.0,
                    velocity: 1.0,
                    patch: PatchId::FIRST,
                },
            })
            .unwrap();
        let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
        for (block_left, block_right) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
            synth.render(block_left, block_right);
        }
        left
    }

    #[test]
    fn a_family_not_built_yet_sounds_as_the_classic_shapes() {
        let classic = play(&mut synth(), 128);
        let mut asking = synth();
        ask_for(&mut asking, WaveFamily::Sync);
        let first = play(&mut asking, 128);
        assert_eq!(
            classic.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
            first.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_built_family_is_another_finite_bounded_sound_and_the_classic_one_is_untouched() {
        let classic = play(&mut synth(), 4_800);
        for family in WaveFamily::EXTRA {
            let mut asking = synth();
            ask_for(&mut asking, family);
            asking.finish_builds();
            let sound = play(&mut asking, 4_800);
            assert!(sound.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{family:?}");
            assert!(sound.iter().any(|s| s.abs() > 0.02), "{family:?} is silent");
            assert_ne!(sound, classic, "{family:?}");
        }
        // Another patch of the same synth, still classic, plays what it did.
        let mut mixed = synth();
        ask_for(&mut mixed, WaveFamily::Formant);
        mixed.finish_builds();
        let patch = mixed.patch(PatchId::new(1).unwrap());
        assert_eq!(patch.voice.family, WaveFamily::Classic);
    }

    #[test]
    fn a_family_survives_a_switch_of_kernel_and_equals_a_synth_built_with_that_kernel() {
        let mut switched = synth();
        ask_for(&mut switched, WaveFamily::Tilt);
        switched.finish_builds();
        switched.set_kernel(Kernel::Jackson);
        switched.finish_builds();
        assert_eq!(switched.kernel(), Kernel::Jackson);
        let mut direct = Synth::new(
            SynthConfig {
                voices: 2,
                queue_capacity: 16,
                voice: VoiceConfig {
                    morph: 3.0,
                    family: WaveFamily::Tilt,
                    ..VoiceConfig::default()
                },
                master_gain: 0.2,
                kernel: Kernel::Jackson,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap();
        direct.finish_builds();
        let bits = |samples: Vec<f32>| samples.iter().map(|s| s.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(play(&mut switched, 2_400)), bits(play(&mut direct, 2_400)));
    }
}
