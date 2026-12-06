//! The sound of a voice: every setting a patch holds, apart from its gain and pan.
//!
//! A voice has no envelope or LFO of its own: it has up to [`EG_COUNT`] envelopes and
//! [`LFO_COUNT`] LFOs that exist when they are on, and [`SLOT_COUNT`] slots that route any of them
//! (or the velocity, the key, a random value) to any target (`modulation.rs`). The default patch
//! is one envelope routed to the level and to the wavetable position.

use crate::envelope::{AdsrConfig, Curve};
use crate::filter::{FilterConfig, FilterMode};
use crate::fm::FmConfig;
use crate::lfo::{LfoConfig, LfoShape};
use crate::modulation::{EG_COUNT, LFO_COUNT, SLOT_COUNT, SlotConfig, Source, Target};
use crate::mono::VoiceMode;
use crate::unison::UnisonConfig;
use crate::wavetable::WaveFamily;

/// An envelope of a patch, and whether it exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EgConfig {
    /// Whether the voice runs the envelope. An envelope that is off is 0 and costs nothing.
    pub on: bool,
    /// Its times and levels.
    pub adsr: AdsrConfig,
}

/// An LFO of a patch, and whether it exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LfoSetting {
    /// Whether the voice runs the LFO. An LFO that is off is 0 and costs nothing.
    pub on: bool,
    /// Its rate, shape and fade-in.
    pub lfo: LfoConfig,
}

/// The sound of a voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceConfig {
    /// The wavetable position before anything moves it: 0 sine, 1 triangle, 2 square, 3 saw in the
    /// classic family; in another, 0 to 3 is spread over its frames.
    pub morph: f32,
    /// Which family of wave frames the position sweeps through.
    pub family: WaveFamily,
    /// The output level before anything moves it, 0 to 1. At 0 the voice is silent until a slot
    /// raises it (the default patch routes envelope 1 to it).
    pub level: f32,
    /// How much white noise is mixed with the oscillator, before the filter, 0 to 1.
    pub noise: f32,
    /// The share of the cycle the square (position 2) spends high: 0.5 is the square itself.
    pub pulse_width: f32,
    /// The FM pair, mixed with the wavetable oscillator; off by default.
    pub fm: FmConfig,
    /// The envelopes, 0 to 1 sources.
    pub envelopes: [EgConfig; EG_COUNT],
    /// The LFOs, −1 to 1 sources.
    pub lfos: [LfoSetting; LFO_COUNT],
    /// The modulation slots: a source moving a target.
    pub slots: [SlotConfig; SLOT_COUNT],
    /// The copies of each note; one by default.
    pub unison: UnisonConfig,
    /// How the patch gives notes to voices: poly by default.
    pub mode: VoiceMode,
    /// How long a legato note takes to glide to its pitch, in seconds.
    pub glide_seconds: f32,
    /// How far each unison copy's pitch and the filter's cutoff wander, 0 to 1 (0 is none).
    pub drift: f32,
    /// The resonant filter after the oscillator; off by default.
    pub filter: FilterConfig,
    /// The fade-out of a voice that is stolen, in seconds (2 ms avoids a click).
    pub steal_fade_seconds: f32,
}

/// An envelope that is off, at its starting times.
const EG_OFF: EgConfig = EgConfig {
    on: false,
    adsr: AdsrConfig {
        curve: Curve::Linear,
        attack_seconds: 0.005,
        decay_seconds: 0.3,
        sustain: 0.5,
        release_seconds: 0.2,
    },
};

/// An LFO that is off, at a gentle vibrato's rate.
const LFO_OFF: LfoSetting = LfoSetting {
    on: false,
    lfo: LfoConfig {
        rate_hz: 5.0,
        shape: LfoShape::Sine,
        fade_seconds: 0.0,
    },
};

/// The slots of the default patch: envelope 1 raises the level, and moves the wavetable position
/// from sine toward triangle at the attack.
const DEFAULT_SLOTS: [SlotConfig; SLOT_COUNT] = {
    let mut slots = [SlotConfig::EMPTY; SLOT_COUNT];
    slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    slots[1] = SlotConfig::new(Source::Eg1, 0.2, Target::Wavetable);
    slots
};

/// A gently bright organ-like tone: sine to triangle, brighter at the attack.
pub const DEFAULT_VOICE: VoiceConfig = VoiceConfig {
    morph: 0.4,
    family: WaveFamily::Classic,
    level: 0.0,
    noise: 0.0,
    pulse_width: 0.5,
    fm: FmConfig {
        level: 0.0,
        ratio: 1.0,
        index: 2.0,
    },
    envelopes: [
        EgConfig {
            on: true,
            adsr: AdsrConfig {
                curve: Curve::Linear,
                attack_seconds: 0.012,
                decay_seconds: 0.15,
                sustain: 0.75,
                release_seconds: 0.25,
            },
        },
        EG_OFF,
        EG_OFF,
        EG_OFF,
    ],
    lfos: [LFO_OFF; LFO_COUNT],
    slots: DEFAULT_SLOTS,
    unison: UnisonConfig::SINGLE,
    mode: VoiceMode::Poly,
    glide_seconds: 0.08,
    drift: 0.0,
    filter: FilterConfig {
        mode: FilterMode::Off,
        cutoff_hz: 20_000.0,
        resonance: 0.0,
        key_track: 0.0,
        velocity_octaves: 0.0,
    },
    steal_fade_seconds: 0.002,
};

impl VoiceConfig {
    /// The default voice with envelope 1 shaped as `adsr`, routed only to the level: the
    /// wavetable position stays where `morph` puts it. For a steady, predictable tone.
    #[must_use]
    pub const fn plain(adsr: AdsrConfig) -> Self {
        let mut voice = DEFAULT_VOICE;
        voice.envelopes[0].adsr = adsr;
        voice.slots[1] = SlotConfig::EMPTY;
        voice
    }
}

impl Default for VoiceConfig {
    /// [`DEFAULT_VOICE`].
    fn default() -> Self {
        DEFAULT_VOICE
    }
}
