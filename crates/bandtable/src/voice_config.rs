//! The sound of a voice: every setting a patch holds, apart from its gain and pan.

use crate::envelope::{AdsrConfig, Curve};
use crate::filter::{FilterConfig, FilterMode};
use crate::lfo::{LfoConfig, LfoShape};
use crate::modulation::{SLOT_COUNT, SlotConfig};
use crate::unison::UnisonConfig;

/// The sound of a voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceConfig {
    /// The morph position when the morph envelope is at zero: 0 sine, 1 triangle, 2 square, 3 saw.
    pub morph: f32,
    /// How far the morph envelope (0 to 1) moves the position.
    pub morph_depth: f32,
    /// The shape of the morph envelope.
    pub morph_envelope: AdsrConfig,
    /// The morph LFO's rate in hertz.
    pub lfo_rate_hz: f32,
    /// How far the LFO (−1 to 1) moves the position.
    pub lfo_depth: f32,
    /// The shape of LFO 1, the morph LFO.
    pub lfo_shape: LfoShape,
    /// LFO 2, which only the modulation slots use.
    pub lfo2: LfoConfig,
    /// How much white noise is mixed with the oscillator, before the filter, 0 to 1.
    pub noise: f32,
    /// The modulation slots: a source moving a target.
    pub slots: [SlotConfig; SLOT_COUNT],
    /// The loudness envelope.
    pub amplitude: AdsrConfig,
    /// The share of the cycle the square (position 2) spends high: 0.5 is the square itself.
    pub pulse_width: f32,
    /// The copies of each note; one by default.
    pub unison: UnisonConfig,
    /// The resonant filter after the oscillator; off by default.
    pub filter: FilterConfig,
    /// The fade-out of a voice that is stolen, in seconds (2 ms avoids a click).
    pub steal_fade_seconds: f32,
}

/// A gently bright organ-like tone: sine to triangle, brighter at the attack.
pub const DEFAULT_VOICE: VoiceConfig = VoiceConfig {
    morph: 0.4,
    morph_depth: 1.2,
    morph_envelope: AdsrConfig {
        curve: Curve::Linear,
        attack_seconds: 0.005,
        decay_seconds: 0.35,
        sustain: 0.15,
        release_seconds: 0.2,
    },
    lfo_rate_hz: 5.0,
    lfo_depth: 0.0,
    lfo_shape: LfoShape::Sine,
    lfo2: LfoConfig {
        rate_hz: 1.0,
        shape: LfoShape::Sine,
        fade_seconds: 0.0,
    },
    noise: 0.0,
    slots: [SlotConfig::EMPTY; SLOT_COUNT],
    amplitude: AdsrConfig {
        curve: Curve::Linear,
        attack_seconds: 0.012,
        decay_seconds: 0.15,
        sustain: 0.75,
        release_seconds: 0.25,
    },
    pulse_width: 0.5,
    unison: UnisonConfig::SINGLE,
    filter: FilterConfig {
        mode: FilterMode::Off,
        cutoff_hz: 20_000.0,
        resonance: 0.0,
        key_track: 0.0,
        velocity_octaves: 0.0,
        envelope: AdsrConfig {
            curve: Curve::Linear,
            attack_seconds: 0.005,
            decay_seconds: 0.3,
            sustain: 0.5,
            release_seconds: 0.2,
        },
        envelope_octaves: 0.0,
    },
    steal_fade_seconds: 0.002,
};

impl Default for VoiceConfig {
    /// [`DEFAULT_VOICE`].
    fn default() -> Self {
        DEFAULT_VOICE
    }
}
