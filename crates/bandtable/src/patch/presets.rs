//! Named starting points for a patch's sound. Each is a whole [`VoiceConfig`] inside every range
//! of the parameter table; the page offers them in each voice's menu (plans/archive/player.md, P.7).
//!
//! They are named after the family of sound they resemble: a single wavetable voice can only
//! suggest a flute or a reed, not imitate one. Each is one envelope routed to the level and to the
//! wavetable position, and some an LFO on the position (a vibrato of the tone); Reed and Strings also
//! pass through a gentle low-pass, which the envelope of Strings opens as it swells. The pads are in
//! `pads.rs`.

use super::pads::{CHOIR_PAD, GLASS_PAD, SOFT_FM_PAD, STRING_PAD, WARM_PAD};
use super::preset_parts::{BLANK, adsr, exponential, lfo, low_pass, unison, voice};
use crate::fm::FmConfig;
use crate::lfo::LfoShape;
use crate::modulation::{SlotConfig, Source, Target};
use crate::mono::VoiceMode;
use crate::voice_config::{DEFAULT_VOICE, VoiceConfig};

/// A named sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// What the menu says.
    pub name: &'static str,
    /// The section of the menu it is listed in.
    pub group: PresetGroup,
    /// The sound.
    pub voice: VoiceConfig,
}

/// A section of the preset menu (plans/archive/synth-polish.md, P.5, the owner's grouping).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresetGroup {
    /// Organ stops: the default, Flute, Principal and Reed.
    Organ,
    /// Strings and brass.
    Orchestral,
    /// Slow, sustained pads.
    Pads,
    /// Synthesizer lines: bass, lead, the modular and the pure sine.
    Synth,
    /// Struck sounds and soft FM.
    Bells,
}

impl PresetGroup {
    /// Every section, in the menu's order.
    pub const ALL: [Self; 5] = [Self::Organ, Self::Orchestral, Self::Pads, Self::Synth, Self::Bells];

    /// A stable name for code.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Organ => "organ",
            Self::Orchestral => "orchestral",
            Self::Pads => "pads",
            Self::Synth => "synth",
            Self::Bells => "bells",
        }
    }

    /// What the menu says.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Organ => "Organ",
            Self::Orchestral => "Orchestral",
            Self::Pads => "Pads",
            Self::Synth => "Synth",
            Self::Bells => "Bells",
        }
    }
}

/// A preset's table entry.
const fn preset(name: &'static str, group: PresetGroup, voice: &VoiceConfig) -> Preset {
    Preset {
        name,
        group,
        voice: *voice,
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
    voice.unison = unison(2, 8.0, 0.4);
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
    voice.unison = unison(2, 6.0, 0.3);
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

/// Every preset; the first is the synth's default sound.
///
/// Each names its section of the menu ([`PresetGroup`]); the sounds come from plans/archive/player.md (P.7),
/// plans/archive/synth-sounds.md (S.9) and plans/archive/synth-polish.md (P.5).
///
/// The order is the order sounds were added, which tests and the golden file index; the menu lists them
/// by [`PresetGroup`], keeping this order within a section.
pub const PRESETS: [Preset; 16] = [
    preset("Organ", PresetGroup::Organ, &DEFAULT_VOICE),
    // −5 dB: a near-sine is louder than the others after the wavetables' loudness rule; at this level a
    // four-voice chord stays under Organ's peak (plans/archive/synth-polish.md, P.4).
    preset(
        "Flute",
        PresetGroup::Organ,
        &voice(0.1, (adsr(0.06, 0.1, 0.9, 0.15), 0.56), 0.08, Some((4.5, 0.02))),
    ),
    preset(
        "Principal",
        PresetGroup::Organ,
        &voice(0.7, (adsr(0.02, 0.05, 0.95, 0.08), 1.0), 0.15, None),
    ),
    preset("Reed", PresetGroup::Organ, &REED),
    preset("Strings", PresetGroup::Orchestral, &STRINGS),
    // −7 dB: a sine is the loudest table after the wavetables' loudness rule; at this level a four-voice chord
    // stays under Organ's peak (plans/archive/synth-polish.md, P.4).
    preset(
        "Pure",
        PresetGroup::Synth,
        &voice(0.0, (adsr(0.01, 0.05, 1.0, 0.15), 0.45), 0.0, None),
    ),
    preset("String pad", PresetGroup::Pads, &STRING_PAD),
    preset("Bass", PresetGroup::Synth, &BASS),
    preset("Lead", PresetGroup::Synth, &LEAD),
    preset("Bell", PresetGroup::Bells, &BELL),
    preset("Brass", PresetGroup::Orchestral, &BRASS),
    preset("Switched-On", PresetGroup::Synth, &SWITCHED_ON),
    preset("Warm pad", PresetGroup::Pads, &WARM_PAD),
    preset("Glass pad", PresetGroup::Pads, &GLASS_PAD),
    preset("Choir pad", PresetGroup::Pads, &CHOIR_PAD),
    preset("Soft FM pad", PresetGroup::Bells, &SOFT_FM_PAD),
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
    fn every_section_of_the_menu_has_a_preset_and_keys_are_unique() {
        for group in PresetGroup::ALL {
            assert!(PRESETS.iter().any(|preset| preset.group == group), "{}", group.key());
        }
        let mut keys: alloc::vec::Vec<&str> = PresetGroup::ALL.iter().map(|group| group.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), PresetGroup::ALL.len());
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
