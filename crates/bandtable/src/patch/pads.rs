//! The pad presets: slow, wide, sustained sounds (plans/archive/synth-sounds.md, S.9, and
//! plans/archive/synth-polish.md, P.5). A preset holds no effect sends, so each pad's chorus, delay or
//! reverb is the mixer strip's to set.

use super::preset_parts::{BLANK, adsr, lfo, low_pass, unison};
use crate::fm::FmConfig;
use crate::lfo::LfoShape;
use crate::modulation::{SlotConfig, Source, Target};
use crate::voice_config::VoiceConfig;
use crate::wavetable::WaveFamily;

/// Five saw copies spread wide, slowly brightening and dimming: a string pad, for the chorus send.
pub(super) const STRING_PAD: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 3.0;
    voice.unison = unison(5, 20.0, 0.8);
    voice.filter = low_pass(2_400.0, 0.12, 0.5);
    voice.envelopes[0] = adsr(0.35, 0.5, 0.8, 0.7);
    voice.lfos[0] = lfo(0.3, LfoShape::Triangle);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Lfo1, 0.05, Target::Cutoff);
    voice.drift = 0.5;
    voice
};

/// Six saw copies, detuned and spread wide, under a low-pass that a slow second envelope opens and
/// a slower LFO stirs: a warm pad, for the chorus send.
pub(super) const WARM_PAD: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 3.0;
    voice.unison = unison(6, 14.0, 0.9);
    voice.filter = low_pass(700.0, 0.15, 0.4);
    voice.envelopes[0] = adsr(0.6, 1.0, 0.9, 1.2);
    voice.envelopes[1] = adsr(1.5, 2.0, 0.6, 1.2);
    voice.lfos[0] = lfo(0.15, LfoShape::Triangle);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Eg2, 0.2, Target::Cutoff);
    voice.slots[2] = SlotConfig::new(Source::Lfo1, 0.03, Target::Cutoff);
    voice.drift = 0.6;
    voice
};

/// The hard-sync family, its slave ratio swept around 4 by a slow LFO, three copies, through an
/// open low-pass: a glassy pad, for the delay send.
pub(super) const GLASS_PAD: VoiceConfig = {
    let mut voice = BLANK;
    voice.family = WaveFamily::Sync;
    voice.morph = 1.2;
    voice.unison = unison(3, 8.0, 0.6);
    voice.filter = low_pass(5_000.0, 0.1, 0.5);
    voice.envelopes[0] = adsr(0.4, 1.0, 0.85, 1.5);
    voice.lfos[0] = lfo(0.2, LfoShape::Sine);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Lfo1, 0.15, Target::Wavetable);
    voice.drift = 0.3;
    voice
};

/// The formant family moving slowly between "oh" and "ah", three voices of a choir slightly apart,
/// and a vibrato that fades in: a choir pad, for the reverb.
pub(super) const CHOIR_PAD: VoiceConfig = {
    let mut voice = BLANK;
    voice.family = WaveFamily::Formant;
    voice.morph = 1.0;
    voice.unison = unison(3, 10.0, 0.7);
    voice.filter = low_pass(4_000.0, 0.05, 0.5);
    voice.envelopes[0] = adsr(0.5, 0.8, 0.9, 1.0);
    voice.lfos[0] = lfo(0.12, LfoShape::Sine);
    voice.lfos[1] = lfo(5.0, LfoShape::Sine);
    voice.lfos[1].lfo.fade_seconds = 1.0;
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Lfo1, 0.2, Target::Wavetable);
    voice.slots[2] = SlotConfig::new(Source::Lfo2, 0.003, Target::Pitch);
    voice.drift = 0.3;
    voice
};

/// A two-operator pair at a harmonic ratio and a low index that a slow envelope raises a little,
/// over two sine copies a few cents apart that beat gently beneath it (the pair itself is not
/// copied, and at an FM level of 1 the copies would be silent): a soft FM pad, for the chorus send.
pub(super) const SOFT_FM_PAD: VoiceConfig = {
    let mut voice = BLANK;
    voice.morph = 0.0;
    voice.fm = FmConfig {
        level: 0.6,
        ratio: 2.0,
        index: 0.6,
    };
    voice.unison = unison(2, 6.0, 0.5);
    voice.envelopes[0] = adsr(0.5, 1.0, 0.9, 1.2);
    voice.envelopes[1] = adsr(0.8, 2.0, 0.5, 1.2);
    voice.slots[0] = SlotConfig::new(Source::Eg1, 1.0, Target::Level);
    voice.slots[1] = SlotConfig::new(Source::Eg2, 0.08, Target::FmIndex);
    voice
};
