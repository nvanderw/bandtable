//! Golden audio and determinism (docs/synth.md, plans/archive/phase-0.md 0.9).
//!
//! A fixed event list renders to `tests/fixtures/audio/chord_progression.f32` (little-endian
//! `f32`, stereo, interleaved left first) within a tolerance of 1e-5: never bit-exact across
//! platforms. `UPDATE_GOLDEN=1`
//! rewrites the file; any regeneration must be justified in its commit message
//! (docs/evaluation.md).

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use mt_synth::{EventKind, NoteKey, PRESETS, PatchId, Synth, SynthConfig, SynthEvent};

    const RATE: f32 = 8_000.0;
    const FRAMES: usize = 8_000;
    const TOLERANCE: f32 = 1e-5;

    /// A short I–IV–V–I in C with a unison (two voices on G4) and a stolen voice (three voices
    /// on a two-voice synth), so the golden file covers the pool's edge cases too.
    fn events() -> Vec<SynthEvent> {
        let notes: [(u32, f32, u64, u64); 9] = [
            (0, 261.63, 0, 1_500),
            (1, 392.0, 0, 1_500),
            (2, 392.0, 0, 1_500),
            (3, 349.23, 2_000, 3_500),
            (4, 440.0, 2_000, 3_500),
            (5, 392.0, 4_000, 5_500),
            (6, 493.88, 4_000, 5_500),
            (7, 261.63, 6_000, 7_500),
            (8, 329.63, 6_100, 7_500),
        ];
        notes
            .into_iter()
            .flat_map(|(key, frequency_hz, start, end)| {
                [
                    SynthEvent {
                        frame: start,
                        kind: EventKind::NoteOn {
                            key: NoteKey(key),
                            frequency_hz,
                            velocity: 0.8,
                            patch: PatchId::FIRST,
                        },
                    },
                    SynthEvent {
                        frame: end,
                        kind: EventKind::NoteOff { key: NoteKey(key) },
                    },
                ]
            })
            .collect()
    }

    fn render() -> Vec<f32> {
        let config = SynthConfig {
            voices: 2,
            queue_capacity: 64,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, RATE).unwrap();
        for event in events() {
            synth.schedule(event).unwrap();
        }
        let mut left = vec![0.0_f32; FRAMES];
        let mut right = vec![0.0_f32; FRAMES];
        // Blocks of 100 frames: the rendering must not depend on how it is cut (see the synth's own
        // unit test), so the golden file is independent of the block size too.
        for (block_left, block_right) in left.chunks_mut(100).zip(right.chunks_mut(100)) {
            synth.render(block_left, block_right);
        }
        // Interleaved, left first, as in a stereo WAV file.
        left.iter()
            .zip(&right)
            .flat_map(|(sample_left, sample_right)| [*sample_left, *sample_right])
            .collect()
    }

    fn golden_path() -> PathBuf {
        [
            env!("CARGO_MANIFEST_DIR"),
            "..",
            "..",
            "tests",
            "fixtures",
            "audio",
            "chord_progression.f32",
        ]
        .iter()
        .collect()
    }

    /// Where the synth presets' reference is: one note of each (the synthesizer sounds, from "String
    /// pad" on) at 220 Hz for 0.3 s, then released, left channel only, one after the other.
    fn presets_path() -> PathBuf {
        let mut path = golden_path();
        path.set_file_name("presets.f32");
        path
    }

    /// The first preset that is a synthesizer sound, in `PRESETS`.
    const FIRST_SYNTH_PRESET: usize = 6;

    fn render_presets() -> Vec<f32> {
        let mut all = Vec::new();
        for preset in PRESETS.iter().skip(FIRST_SYNTH_PRESET) {
            let mut synth = Synth::new(
                SynthConfig {
                    voices: 1,
                    queue_capacity: 8,
                    voice: preset.voice,
                    ..SynthConfig::default()
                },
                RATE,
            )
            .unwrap();
            // A pad on a wave family is pinned as that family, not as the classic shapes it plays
            // until the family's tables are built.
            synth.finish_builds();
            for (frame, kind) in [
                (
                    0,
                    EventKind::NoteOn {
                        key: NoteKey(1),
                        frequency_hz: 220.0,
                        velocity: 0.8,
                        patch: PatchId::FIRST,
                    },
                ),
                (2_400, EventKind::NoteOff { key: NoteKey(1) }),
            ] {
                synth.schedule(SynthEvent { frame, kind }).unwrap();
            }
            let (mut left, mut right) = (vec![0.0_f32; 4_000], vec![0.0_f32; 4_000]);
            for (block_left, block_right) in left.chunks_mut(100).zip(right.chunks_mut(100)) {
                synth.render(block_left, block_right);
            }
            assert!(left.iter().all(|sample| sample.is_finite()), "{}", preset.name);
            assert!(left.iter().any(|sample| sample.abs() > 0.02), "{} is silent", preset.name);
            all.extend(left);
        }
        all
    }

    #[test]
    fn the_synth_presets_match_the_committed_reference() {
        let rendered = render_presets();
        let path = presets_path();
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            let bytes: Vec<u8> = rendered.iter().flat_map(|sample| sample.to_le_bytes()).collect();
            std::fs::write(&path, bytes).unwrap();
        }
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("missing {}: {error}; create it with UPDATE_GOLDEN=1", path.display()));
        let reference: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|chunk| f32::from_le_bytes(*chunk))
            .collect();
        assert_eq!(reference.len(), rendered.len(), "length differs");
        let worst = reference
            .iter()
            .zip(&rendered)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst <= TOLERANCE, "differs from the reference by {worst}");
    }

    #[test]
    fn the_same_events_render_bit_identically_twice() {
        let first = render();
        let second = render();
        let identical = first.iter().zip(&second).all(|(a, b)| a.to_bits() == b.to_bits());
        assert!(identical, "rendering is not deterministic");
        assert!(first.iter().any(|sample| sample.abs() > 0.05), "silent");
    }

    #[test]
    fn the_render_matches_the_committed_reference() {
        let rendered = render();
        let path = golden_path();
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            let bytes: Vec<u8> = rendered.iter().flat_map(|sample| sample.to_le_bytes()).collect();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, bytes).unwrap();
        }
        let bytes = std::fs::read(&path).unwrap_or_else(|error| {
            panic!(
                "missing golden file {}: {error}; create it with UPDATE_GOLDEN=1",
                path.display()
            )
        });
        let reference: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|chunk| f32::from_le_bytes(*chunk))
            .collect();
        assert_eq!(reference.len(), rendered.len(), "length differs");
        let worst = reference
            .iter()
            .zip(&rendered)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst <= TOLERANCE, "differs from the reference by {worst}");
    }
}
