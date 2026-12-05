//! Modulation slots: a source (an envelope, an LFO, the velocity, the key, a random value) moving
//! a target setting by a signed amount.
//!
//! The routing is fixed-size and has one level: sources move sound settings, never other
//! sources. Each source is computed once per sample, and each target is a sum of what moves it.
//! A slot whose source is None, or whose amount is zero, is skipped.
//!
//! **No clicks.** A slot's amount glides to its setting. When its source or target changes while a
//! note sounds, the amount ramps to zero, the routing switches, and it ramps back, so a change of
//! routing never steps. A new note starts at its settings.

/// What moves a target.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Source {
    /// Nothing: the slot is empty.
    #[default]
    None,
    /// The loudness envelope, 0 to 1.
    LoudnessEnvelope,
    /// The wavetable envelope, 0 to 1.
    WavetableEnvelope,
    /// The filter envelope, 0 to 1.
    FilterEnvelope,
    /// LFO 1, −1 to 1.
    Lfo1,
    /// LFO 2 (after its fade-in), −1 to 1.
    Lfo2,
    /// The note's velocity, 0 to 1.
    Velocity,
    /// The key: octaves from middle C, divided by 4, clamped to −1 to 1.
    Key,
    /// A random value drawn once for each note, −1 to 1.
    Random,
}

impl Source {
    /// The source a patch-table value names, read to the nearest whole number.
    #[must_use]
    pub const fn from_value(value: f32) -> Self {
        match round_index(value) {
            1 => Self::LoudnessEnvelope,
            2 => Self::WavetableEnvelope,
            3 => Self::FilterEnvelope,
            4 => Self::Lfo1,
            5 => Self::Lfo2,
            6 => Self::Velocity,
            7 => Self::Key,
            8 => Self::Random,
            _ => Self::None,
        }
    }

    /// Its value in the patch table.
    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::LoudnessEnvelope => 1.0,
            Self::WavetableEnvelope => 2.0,
            Self::FilterEnvelope => 3.0,
            Self::Lfo1 => 4.0,
            Self::Lfo2 => 5.0,
            Self::Velocity => 6.0,
            Self::Key => 7.0,
            Self::Random => 8.0,
        }
    }
}

/// What a source moves.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Target {
    /// The pitch.
    #[default]
    Pitch,
    /// The wavetable position.
    Wavetable,
    /// The pulse width.
    PulseWidth,
    /// The filter's cutoff.
    Cutoff,
    /// The filter's resonance.
    Resonance,
    /// The amount of noise.
    Noise,
    /// The level.
    Level,
    /// The place in the stereo image.
    Pan,
}

impl Target {
    /// The target a patch-table value names, read to the nearest whole number.
    #[must_use]
    pub const fn from_value(value: f32) -> Self {
        match round_index(value) {
            1 => Self::Wavetable,
            2 => Self::PulseWidth,
            3 => Self::Cutoff,
            4 => Self::Resonance,
            5 => Self::Noise,
            6 => Self::Level,
            7 => Self::Pan,
            _ => Self::Pitch,
        }
    }

    /// Its value in the patch table.
    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::Pitch => 0.0,
            Self::Wavetable => 1.0,
            Self::PulseWidth => 2.0,
            Self::Cutoff => 3.0,
            Self::Resonance => 4.0,
            Self::Noise => 5.0,
            Self::Level => 6.0,
            Self::Pan => 7.0,
        }
    }

    /// How far an amount of 1 moves this target, in its own units.
    pub(crate) const fn full_scale(self) -> f32 {
        match self {
            Self::Pitch => TARGETS[0].full_scale,
            Self::Wavetable => TARGETS[1].full_scale,
            Self::PulseWidth => TARGETS[2].full_scale,
            Self::Cutoff => TARGETS[3].full_scale,
            Self::Resonance => TARGETS[4].full_scale,
            Self::Noise => TARGETS[5].full_scale,
            Self::Level => TARGETS[6].full_scale,
            Self::Pan => TARGETS[7].full_scale,
        }
    }
}

/// A whole number from 0 to 9 nearest to `value` (anything else is 0): the table's choices are
/// few, and `as` is denied.
const fn round_index(value: f32) -> u8 {
    if value < 0.5 {
        0
    } else if value < 1.5 {
        1
    } else if value < 2.5 {
        2
    } else if value < 3.5 {
        3
    } else if value < 4.5 {
        4
    } else if value < 5.5 {
        5
    } else if value < 6.5 {
        6
    } else if value < 7.5 {
        7
    } else if value < 8.5 {
        8
    } else {
        0
    }
}

/// One slot's setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotConfig {
    /// What moves.
    pub source: Source,
    /// How far, −1 to 1: 1 is the target's full scale when the source is at 1.
    pub amount: f32,
    /// What is moved.
    pub target: Target,
}

impl SlotConfig {
    /// An empty slot.
    pub const EMPTY: Self = Self {
        source: Source::None,
        amount: 0.0,
        target: Target::Pitch,
    };
}

/// How many slots a patch has.
pub const SLOT_COUNT: usize = 6;

/// What a target is, for the page: its name, unit, and how far an amount of 1 moves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetInfo {
    /// What a person reads.
    pub label: &'static str,
    /// The unit a person reads the sweep in.
    pub unit: &'static str,
    /// The movement of an amount of 1 and a source of 1, in the target's own units (semitones,
    /// octaves, positions…).
    pub full_scale: f32,
    /// Multiply `full_scale` by this to read it in `unit` (100 turns semitones into cents).
    pub display_scale: f32,
    /// The key of the setting this target moves, if it has a control of its own; empty if not
    /// (the pitch, the level and the pan are set by the notes and the mix).
    pub setting: &'static str,
}

/// What a source is, for the page: its name and the range of its values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceInfo {
    /// What a person reads.
    pub label: &'static str,
    /// The lowest value the source takes.
    pub low: f32,
    /// The highest value the source takes.
    pub high: f32,
}

/// Every source, in the order of their numbers.
pub const SOURCES: [SourceInfo; 9] = [
    source("None", (0.0, 0.0)),
    source("Loudness envelope", (0.0, 1.0)),
    source("Wavetable envelope", (0.0, 1.0)),
    source("Filter envelope", (0.0, 1.0)),
    source("LFO 1", (-1.0, 1.0)),
    source("LFO 2", (-1.0, 1.0)),
    source("Velocity", (0.0, 1.0)),
    source("Key", (-1.0, 1.0)),
    source("Random", (-1.0, 1.0)),
];

const fn source(label: &'static str, (low, high): (f32, f32)) -> SourceInfo {
    SourceInfo { label, low, high }
}

/// Every target, in the order of their numbers.
pub const TARGETS: [TargetInfo; 8] = [
    target("Pitch", "ct", (24.0, 100.0), ""),
    target("Wavetable", "", (3.0, 1.0), "morph"),
    target("Pulse width", "", (0.45, 1.0), "pulse_width"),
    target("Cutoff", "oct", (8.0, 1.0), "filter_cutoff"),
    target("Resonance", "", (1.0, 1.0), "filter_resonance"),
    target("Noise", "", (1.0, 1.0), "noise"),
    target("Level", "", (1.0, 1.0), ""),
    target("Pan", "", (2.0, 1.0), ""),
];

/// A target's description from its name, unit, (full scale, display scale) and setting.
const fn target(
    label: &'static str,
    unit: &'static str,
    (full_scale, display_scale): (f32, f32),
    setting: &'static str,
) -> TargetInfo {
    TargetInfo {
        label,
        unit,
        full_scale,
        display_scale,
        setting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::{Offsets, Router, Sources};

    const EMPTY: [SlotConfig; SLOT_COUNT] = [SlotConfig::EMPTY; SLOT_COUNT];

    fn sources() -> Sources {
        Sources {
            loudness: 1.0,
            wavetable: 0.5,
            filter: 0.25,
            lfo1: -1.0,
            lfo2: 0.75,
            velocity: 0.8,
            key: 0.5,
            random: -0.3,
        }
    }

    #[test]
    fn values_round_trip_and_names_match_the_numbers() {
        for value in 0..=8_u8 {
            let value = f32::from(value);
            assert_eq!(Source::from_value(value).value().to_bits(), value.to_bits());
        }
        for value in 0..=7_u8 {
            let value = f32::from(value);
            assert_eq!(Target::from_value(value).value().to_bits(), value.to_bits());
        }
        assert_eq!(TARGETS.len(), 8);
    }

    #[test]
    fn the_sources_and_targets_tables_match_the_choices_of_the_patch_table() {
        let choices = |key: &str| {
            let spec = crate::patch::PATCH_PARAMS.iter().find(|spec| spec.key == key).unwrap();
            let crate::patch::Scale::Choice(labels) = spec.scale else {
                panic!("{key} is not a choice");
            };
            labels
        };
        let sources: alloc::vec::Vec<&str> = SOURCES.iter().map(|info| info.label).collect();
        let targets: alloc::vec::Vec<&str> = TARGETS.iter().map(|info| info.label).collect();
        assert_eq!(choices("mod1_source"), sources.as_slice());
        assert_eq!(choices("mod1_target"), targets.as_slice());
        for info in &TARGETS {
            let found = info.setting.is_empty() || crate::patch::PATCH_PARAMS.iter().any(|spec| spec.key == info.setting);
            assert!(found, "{}", info.setting);
        }
    }

    #[test]
    fn an_empty_slot_or_an_amount_of_zero_adds_nothing() {
        let mut router = Router::new();
        router.start(&EMPTY);
        assert_eq!(router.step(&EMPTY, 0.1, &sources()), Offsets::default());
        let mut zero = EMPTY;
        zero[2] = SlotConfig {
            source: Source::Lfo1,
            amount: 0.0,
            target: Target::Cutoff,
        };
        router.start(&zero);
        assert_eq!(router.step(&zero, 0.1, &sources()), Offsets::default());
    }

    #[test]
    fn a_route_adds_source_times_amount_times_the_targets_full_scale() {
        let mut config = EMPTY;
        config[0] = SlotConfig {
            source: Source::Velocity,
            amount: 0.5,
            target: Target::Cutoff,
        };
        config[1] = SlotConfig {
            source: Source::Lfo1,
            amount: 0.25,
            target: Target::Cutoff,
        };
        let mut router = Router::new();
        router.start(&config);
        let offsets = router.step(&config, 0.1, &sources());
        let expected = 0.8 * 0.5 * 8.0 - 0.25 * 8.0;
        assert!((offsets.cutoff_octaves - expected).abs() < 1e-5);
        assert_eq!(offsets.pitch_semitones.to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn changing_a_route_fades_out_switches_and_fades_in_without_a_step() {
        let mut before = EMPTY;
        before[0] = SlotConfig {
            source: Source::Lfo1,
            amount: 1.0,
            target: Target::Pitch,
        };
        let mut after = before;
        after[0].target = Target::Cutoff;
        let mut router = Router::new();
        router.start(&before);
        let mut last = router.step(&before, 0.05, &sources());
        let mut biggest = 0.0_f32;
        for _ in 0..600 {
            let now = router.step(&after, 0.05, &sources());
            biggest = biggest
                .max((now.pitch_semitones - last.pitch_semitones).abs() / 24.0)
                .max((now.cutoff_octaves - last.cutoff_octaves).abs() / 8.0);
            last = now;
        }
        // The amount moves by at most its glide rate per sample, whatever the routing does.
        assert!(biggest <= 0.05 + 1e-4, "{biggest}");
        assert!(
            last.pitch_semitones == 0.0 && (last.cutoff_octaves + 8.0).abs() < 0.05,
            "{last:?}"
        );
    }

    #[test]
    fn whatever_the_amounts_every_offset_stays_inside_its_full_scale() {
        mt_proptest::check!(
            "modulation_offsets_bounded",
            |source| source.vec_of(SLOT_COUNT, SLOT_COUNT, |s| (
                s.usize_in(0, 8),
                s.i32_in(-1000, 1000),
                s.usize_in(0, 7)
            )),
            |slots| {
                let mut config = EMPTY;
                for (slot, (source, amount, target)) in config.iter_mut().zip(slots) {
                    *slot = SlotConfig {
                        source: Source::from_value(f32::from(u8::try_from(*source).unwrap_or(0))),
                        amount: f32::from(i16::try_from(*amount).unwrap_or(0)) / 1000.0,
                        target: Target::from_value(f32::from(u8::try_from(*target).unwrap_or(0))),
                    };
                }
                let mut router = Router::new();
                router.start(&config);
                let offsets = router.step(&config, 0.1, &sources());
                let bound = |value: f32, target: Target| value.abs() <= target.full_scale() * 6.0 + 1e-4;
                offsets.pitch_semitones.is_finite()
                    && bound(offsets.pitch_semitones, Target::Pitch)
                    && bound(offsets.cutoff_octaves, Target::Cutoff)
                    && bound(offsets.wavetable, Target::Wavetable)
            }
        );
    }

    #[test]
    fn an_amount_set_to_zero_ends_exactly_at_zero_and_the_slot_goes_quiet() {
        let mut loud = EMPTY;
        loud[0] = SlotConfig {
            source: Source::Lfo1,
            amount: 0.8,
            target: Target::Cutoff,
        };
        let mut silenced = loud;
        silenced[0].amount = 0.0;
        let mut router = Router::new();
        router.start(&loud);
        for _ in 0..4000 {
            router.step(&silenced, 0.05, &sources());
        }
        assert_eq!(router.step(&silenced, 0.05, &sources()), Offsets::default());
        assert_eq!(router.pitch_reach(&silenced).to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn the_pitch_reach_covers_the_routes_as_they_are_and_as_they_are_set() {
        let mut config = EMPTY;
        let mut router = Router::new();
        router.start(&config);
        assert_eq!(router.pitch_reach(&config).to_bits(), 0.0_f32.to_bits());
        config[0] = SlotConfig {
            source: Source::Lfo1,
            amount: 0.5,
            target: Target::Pitch,
        };
        // Set but not yet playing: the table must already allow for it.
        assert!((router.pitch_reach(&config) - 12.0).abs() < 1e-5);
    }
}
