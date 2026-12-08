//! Named starting points for a patch's sound. Each is a whole [`VoiceConfig`] inside every range
//! of the parameter table; the page offers them in each voice's menu (plans/archive/player.md, P.7).
//!
//! They are named after the family of sound they resemble: a single wavetable voice can only
//! suggest a flute or a reed, not imitate one. Each is one envelope routed to the level and to the
//! wavetable position, and some an LFO on the position (a vibrato of the tone); Reed and Strings also
//! pass through a gentle low-pass, which the envelope of Strings opens as it swells.

use crate::envelope::{AdsrConfig, Curve};
use crate::filter::{FilterConfig, FilterMode};
use crate::fm::FmConfig;
use crate::lfo::{LfoConfig, LfoShape};
use crate::modulation::{SLOT_COUNT, SlotConfig, Source, Target};
use crate::mono::VoiceMode;
use crate::unison::UnisonConfig;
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

/// Envelope 1 as `envelope`, raising the level to `level` and moving the wavetable position by `wave`;
/// LFO 1 at `vibrato` (a rate in hertz and an amount) on the wavetable position, if it has one.
const fn voice(morph: f32, (envelope, level): (EgConfig, f32), wave: f32, vibrato: Option<(f32, f32)>) -> VoiceConfig {
    let mut slots = [SlotConfig::EMPTY; SLOT_COUNT];
    slots[0] = SlotConfig::new(Source::Eg1, level, Target::Level);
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

/// The synth's default voice with no routes: the starting point of the synth presets below.
const BLANK: VoiceConfig = {
    let mut voice = DEFAULT_VOICE;
    voice.slots = [SlotConfig::EMPTY; SLOT_COUNT];
    voice
};

/// `envelope` with its decay and release falling by equal decibels, as a struck or plucked sound does.
const fn exponential(mut envelope: EgConfig) -> EgConfig {
    envelope.adsr.curve = Curve::Exponential;
    envelope
}

/// A low-pass filter at `cutoff_hz` with this `resonance` and key tracking.
const fn low_pass(cutoff_hz: f32, resonance: f32, key_track: f32) -> FilterConfig {
    FilterConfig {
        mode: FilterMode::LowPass,
        cutoff_hz,
        resonance,
        key_track,
        velocity_octaves: 0.0,
    }
}

/// A sine LFO or other shape, on, at `rate_hz`.
const fn lfo(rate_hz: f32, shape: LfoShape) -> LfoSetting {
    LfoSetting {
        on: true,
        lfo: LfoConfig {
            rate_hz,
            shape,
            fade_seconds: 0.0,
        },
    }
}

/// A square-to-saw wave through a gentle low-pass that takes the edge off its buzz: a reed.
const REED: VoiceConfig = {
    let mut voice = voice(2.3, (adsr(0.015, 0.1, 0.85, 0.1), 1.0), 0.12, None);
    voice.filter = low_pass(2_500.0, 0.1, 0.5);
    voice
};

/// A dark saw with vibrato whose attack opens a low-pass as it swells: strings.
const STRINGS: VoiceConfig = {
    let mut voice = voice(2.7, (adsr(0.06, 0.2, 0.85, 0.35), 1.0), -0.15, Some((5.5, 0.03)));
    voice.filter = low_pass(1_800.0, 0.1, 0.5);
    voice.slots[3] = SlotConfig::new(Source::Eg1, 0.15, Target::Cutoff);
    voice
};

/// Five saw copies spread wide, slowly brightening and dimming: a string pad. (Its chorus is the
/// voice's chorus send, a setting of the mixer strip.)
const STRING_PAD: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 3.0;
    voice.unison = UnisonConfig {
        copies: 5,
        detune_cents: 20.0,
        spread: 0.8,
    };
    voice.filter = low_pass(2_400.0, 0.12, 0.5);
    voice.envelopes[0] = adsr(0.35, 0.5, 0.8, 0.7);
    voice.lfos[0] = lfo(0.3, LfoShape::Triangle);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Lfo1, 0.05, Target::Cutoff);
    voice.drift = 0.5;
    voice
};

/// A mono saw through a closed filter that a short envelope opens: a bass.
const BASS: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 3.0;
    voice.mode = VoiceMode::Mono;
    voice.filter = low_pass(450.0, 0.45, 0.4);
    voice.envelopes[0] = adsr(0.005, 0.2, 0.8, 0.1);
    voice.envelopes[1] = exponential(adsr(0.001, 0.25, 0.2, 0.15));
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Eg2, 0.5, Target::Cutoff);
    voice
};

/// A narrow pulse whose width an LFO sweeps, two copies, legato with a short glide: a lead.
const LEAD: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 2.0;
    voice.pulse_width = 0.35;
    voice.mode = VoiceMode::Legato;
    voice.glide_seconds = 0.08;
    voice.unison = UnisonConfig {
        copies: 2,
        detune_cents: 8.0,
        spread: 0.4,
    };
    voice.filter = low_pass(3_500.0, 0.2, 0.5);
    voice.envelopes[0] = adsr(0.01, 0.1, 0.8, 0.25);
    voice.lfos[0] = lfo(0.6, LfoShape::Sine);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Lfo1, 0.3, Target::PulseWidth);
    voice.drift = 0.3;
    voice
};

/// A sine pair at an inharmonic ratio whose index a decaying envelope closes: a bell.
const BELL: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 0.0;
    voice.fm = FmConfig {
        level: 1.0,
        ratio: 3.5,
        index: 0.0,
    };
    voice.envelopes[0] = exponential(adsr(0.001, 1.8, 0.0, 1.5));
    voice.envelopes[1] = exponential(adsr(0.001, 1.6, 0.0, 1.2));
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Eg2, 0.4, Target::FmIndex);
    voice
};

/// Two saw copies through a filter that a slow envelope opens, with a slow attack: brass.
const BRASS: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 3.0;
    voice.unison = UnisonConfig {
        copies: 2,
        detune_cents: 6.0,
        spread: 0.3,
    };
    voice.filter = low_pass(600.0, 0.15, 0.4);
    voice.envelopes[0] = adsr(0.08, 0.2, 0.85, 0.15);
    voice.envelopes[1] = adsr(0.12, 0.3, 0.6, 0.2);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Eg2, 0.3, Target::Cutoff);
    voice
};

/// A mono line on a 1970s modular: a square-to-saw wave through a resonant filter that a plucky
/// envelope opens, a little unsteady, for chorales in the spirit of *Switched-On Bach*
/// (Carlos, 1968) and Tomita's Debussy (1974). Each voice of a score has its own patch, so each
/// is one monophonic line.
const SWITCHED_ON: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 2.4;
    voice.mode = VoiceMode::Mono;
    voice.filter = low_pass(1_800.0, 0.35, 0.6);
    voice.envelopes[0] = adsr(0.004, 0.1, 0.9, 0.06);
    voice.envelopes[1] = adsr(0.002, 0.22, 0.35, 0.12);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Eg2, 0.25, Target::Cutoff);
    voice.drift = 0.4;
    voice
};

/// Every preset; the first is the synth's default sound. The first six suggest acoustic families;
/// the others are synthesizer sounds (plans/archive/synth-sounds.md, S.9).
pub const PRESETS: [Preset; 12] = [
    Preset {
        name: "Organ",
        voice: DEFAULT_VOICE,
    },
    Preset {
        name: "Flute",
        // −5 dB: a near-sine is louder than the others after the wavetables' loudness rule; at this level a
        // four-voice chord stays under Organ's peak (plans/synth-polish.md, P.4).
        voice: voice(0.1, (adsr(0.06, 0.1, 0.9, 0.15), 0.56), 0.08, Some((4.5, 0.02))),
    },
    Preset {
        name: "Principal",
        voice: voice(0.7, (adsr(0.02, 0.05, 0.95, 0.08), 1.0), 0.15, None),
    },
    Preset {
        name: "Reed",
        voice: REED,
    },
    Preset {
        name: "Strings",
        voice: STRINGS,
    },
    Preset {
        name: "Pure",
        // −7 dB: a sine is the loudest table after the wavetables' loudness rule; at this level a four-voice chord
        // stays under Organ's peak (plans/synth-polish.md, P.4).
        voice: voice(0.0, (adsr(0.01, 0.05, 1.0, 0.15), 0.45), 0.0, None),
    },
    Preset {
        name: "String pad",
        voice: STRING_PAD,
    },
    Preset {
        name: "Bass",
        voice: BASS,
    },
    Preset {
        name: "Lead",
        voice: LEAD,
    },
    Preset {
        name: "Bell",
        voice: BELL,
    },
    Preset {
        name: "Brass",
        voice: BRASS,
    },
    Preset {
        name: "Switched-On",
        voice: SWITCHED_ON,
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
