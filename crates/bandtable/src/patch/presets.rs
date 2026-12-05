//! Named starting points for a patch's sound. Each is a whole [`VoiceConfig`] inside every range
//! of the parameter table; the page offers them in each voice's menu (plans/player.md, P.7).
//!
//! They are named after the family of sound they resemble: a single wavetable voice can only
//! suggest a flute or a reed, not imitate one.

use crate::envelope::{AdsrConfig, Curve};
use crate::voice_config::{DEFAULT_VOICE, VoiceConfig};

/// A named sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// What the menu says.
    pub name: &'static str,
    /// The sound.
    pub voice: VoiceConfig,
}

const fn adsr(attack_seconds: f32, decay_seconds: f32, sustain: f32, release_seconds: f32) -> AdsrConfig {
    AdsrConfig {
        curve: Curve::Linear,
        attack_seconds,
        decay_seconds,
        sustain,
        release_seconds,
    }
}

/// Every preset; the first is the synth's default sound.
pub const PRESETS: [Preset; 6] = [
    Preset {
        name: "Organ",
        voice: DEFAULT_VOICE,
    },
    Preset {
        name: "Flute",
        voice: VoiceConfig {
            morph: 0.1,
            morph_depth: 0.25,
            morph_envelope: adsr(0.08, 0.4, 0.2, 0.2),
            lfo_rate_hz: 4.5,
            lfo_depth: 0.06,
            amplitude: adsr(0.06, 0.1, 0.9, 0.15),
            ..DEFAULT_VOICE
        },
    },
    Preset {
        name: "Principal",
        voice: VoiceConfig {
            morph: 0.7,
            morph_depth: 0.5,
            morph_envelope: adsr(0.01, 0.2, 0.2, 0.1),
            lfo_rate_hz: 5.0,
            lfo_depth: 0.0,
            amplitude: adsr(0.02, 0.05, 0.95, 0.08),
            ..DEFAULT_VOICE
        },
    },
    Preset {
        name: "Reed",
        voice: VoiceConfig {
            morph: 2.3,
            morph_depth: 0.4,
            morph_envelope: adsr(0.005, 0.15, 0.3, 0.1),
            lfo_rate_hz: 5.0,
            lfo_depth: 0.0,
            amplitude: adsr(0.015, 0.1, 0.85, 0.1),
            ..DEFAULT_VOICE
        },
    },
    Preset {
        name: "Strings",
        voice: VoiceConfig {
            morph: 2.7,
            morph_depth: -0.5,
            morph_envelope: adsr(0.15, 0.6, 0.6, 0.3),
            lfo_rate_hz: 5.5,
            lfo_depth: 0.08,
            amplitude: adsr(0.12, 0.2, 0.85, 0.35),
            ..DEFAULT_VOICE
        },
    },
    Preset {
        name: "Pure",
        voice: VoiceConfig {
            morph: 0.0,
            morph_depth: 0.0,
            lfo_rate_hz: 5.0,
            lfo_depth: 0.0,
            amplitude: adsr(0.01, 0.05, 1.0, 0.15),
            ..DEFAULT_VOICE
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::{PATCH_PARAMS, Patch};

    #[test]
    fn every_preset_is_inside_every_range_and_names_are_unique() {
        for preset in &PRESETS {
            let patch = Patch {
                voice: preset.voice,
                ..Patch::default()
            };
            for spec in &PATCH_PARAMS {
                let value = patch.get(spec.id).unwrap();
                assert!(
                    (spec.min..=spec.max).contains(&value),
                    "{}: {} = {value}",
                    preset.name,
                    spec.key
                );
            }
        }
        let mut names: alloc::vec::Vec<&str> = PRESETS.iter().map(|preset| preset.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PRESETS.len());
        assert_eq!(PRESETS[0].voice, DEFAULT_VOICE);
    }
}
