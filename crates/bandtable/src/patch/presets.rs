//! Named starting points for a patch's sound. Each is a whole [`VoiceConfig`] inside every range
//! of the parameter table; the page offers them in each voice's menu (plans/player.md, P.7).
//!
//! They are named after the family of sound they resemble: a single wavetable voice can only
//! suggest a flute or a reed, not imitate one. Each is one envelope routed to the level and to the
//! wavetable position, and some an LFO on the position (a vibrato of the tone).

use crate::envelope::{AdsrConfig, Curve};
use crate::lfo::{LfoConfig, LfoShape};
use crate::modulation::{SLOT_COUNT, SlotConfig, Source, Target};
use crate::voice_config::{DEFAULT_VOICE, EgConfig, LfoSetting, VoiceConfig};

/// A named sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// What the menu says.
    pub name: &'static str,
    /// The sound.
    pub voice: VoiceConfig,
}

const fn adsr(attack_seconds: f32, decay_seconds: f32, sustain: f32, release_seconds: f32) -> EgConfig {
    EgConfig {
        on: true,
        adsr: AdsrConfig {
            curve: Curve::Linear,
            attack_seconds,
            decay_seconds,
            sustain,
            release_seconds,
        },
    }
}

/// Envelope 1 as `envelope`, routed to the level and, by `wave`, to the wavetable position;
/// LFO 1 at `vibrato` (a rate in hertz and an amount) on the wavetable position, if it has one.
const fn voice(morph: f32, envelope: EgConfig, wave: f32, vibrato: Option<(f32, f32)>) -> VoiceConfig {
    let mut slots = [SlotConfig::EMPTY; SLOT_COUNT];
    slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    slots[1] = SlotConfig::new(Source::Eg1, wave, Target::Wavetable);
    let mut voice = DEFAULT_VOICE;
    voice.morph = morph;
    voice.envelopes[0] = envelope;
    if let Some((rate_hz, amount)) = vibrato {
        voice.lfos[0] = LfoSetting {
            on: true,
            lfo: LfoConfig {
                rate_hz,
                shape: LfoShape::Sine,
                fade_seconds: 0.0,
            },
        };
        slots[2] = SlotConfig::new(Source::Lfo1, amount, Target::Wavetable);
    }
    voice.slots = slots;
    voice
}

/// Every preset; the first is the synth's default sound.
pub const PRESETS: [Preset; 6] = [
    Preset {
        name: "Organ",
        voice: DEFAULT_VOICE,
    },
    Preset {
        name: "Flute",
        voice: voice(0.1, adsr(0.06, 0.1, 0.9, 0.15), 0.08, Some((4.5, 0.02))),
    },
    Preset {
        name: "Principal",
        voice: voice(0.7, adsr(0.02, 0.05, 0.95, 0.08), 0.15, None),
    },
    Preset {
        name: "Reed",
        voice: voice(2.3, adsr(0.015, 0.1, 0.85, 0.1), 0.12, None),
    },
    Preset {
        name: "Strings",
        voice: voice(2.7, adsr(0.12, 0.2, 0.85, 0.35), -0.15, Some((5.5, 0.03))),
    },
    Preset {
        name: "Pure",
        voice: voice(0.0, adsr(0.01, 0.05, 1.0, 0.15), 0.0, None),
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

    #[test]
    fn every_preset_has_an_envelope_on_its_level() {
        for preset in &PRESETS {
            let voice = preset.voice;
            let level = voice
                .slots
                .iter()
                .any(|slot| slot.source == Source::Eg1 && slot.target == Target::Level && slot.amount > 0.0);
            assert!(level && voice.envelopes[0].on, "{}", preset.name);
        }
    }
}
