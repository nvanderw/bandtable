//! Every preset leaves the limiter alone for an ordinary chord (plans/archive/synth-polish.md, P.4): four
//! voices at velocity 0.8 peak under its threshold of 0.9, so the limiter is a safety net for dense
//! textures, not a part of each preset's sound.

#[cfg(test)]
mod tests {
    use bandtable::{EventKind, NoteKey, PRESETS, PatchId, Synth, SynthConfig, SynthEvent};

    const RATE: f32 = 48_000.0;

    /// Below the limiter's threshold of 0.9 with a little room: a peak at 0.9 is one it caught.
    const HIGHEST_PEAK: f32 = 0.85;

    /// The peak of a C major chord (C4, E4, G4, C5) on `preset`, held a second and released.
    fn chord_peak(preset: &bandtable::Preset) -> f32 {
        let config = SynthConfig {
            queue_capacity: 16,
            voice: preset.voice,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, RATE).unwrap();
        for (key, frequency_hz) in (0_u32..).zip([261.63_f32, 329.63, 392.0, 523.25]) {
            let key = NoteKey(key);
            let on = EventKind::NoteOn {
                key,
                frequency_hz,
                velocity: 0.8,
                patch: PatchId::FIRST,
            };
            synth.schedule(SynthEvent { frame: 0, kind: on }).unwrap();
            synth
                .schedule(SynthEvent {
                    frame: 48_000,
                    kind: EventKind::NoteOff { key },
                })
                .unwrap();
        }
        let (mut left, mut right) = (vec![0.0_f32; 96_000], vec![0.0_f32; 96_000]);
        for (block_left, block_right) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
            synth.render(block_left, block_right);
        }
        left.iter().chain(&right).fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    }

    #[test]
    fn a_four_voice_chord_on_any_preset_stays_under_the_limiter() {
        let peaks: Vec<(&str, f32)> = PRESETS.iter().map(|preset| (preset.name, chord_peak(preset))).collect();
        assert!(peaks.iter().all(|(_, peak)| *peak < HIGHEST_PEAK), "{peaks:?}");
    }
}
