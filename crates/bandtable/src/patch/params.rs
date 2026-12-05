//! Every setting of a patch, as a table: its number, name, unit, range and scale.
//!
//! The table is the one place a patch setting is described. The synth validates against it, the
//! C ABI addresses settings by its numbers (`synth_set_param`), and `cargo xtask codegen` writes
//! it to `web/src/generated/synth_params.ts`, so the page builds its controls from it and never
//! hand-writes a copy (docs/workspace.md).

use super::{InvalidPatch, Patch};
use crate::envelope::Curve;

/// How a control should move through a range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// Evenly.
    Linear,
    /// By ratios, for times and rates that span decades.
    Logarithmic,
    /// In whole steps, such as a count of copies. Only whole numbers are accepted.
    Integer,
    /// One of a list of named options; the value is the option's number, and only whole numbers
    /// in range are accepted. The range is `0..labels.len() - 1`.
    Choice(&'static [&'static str]),
}

impl Scale {
    /// `true` if only whole numbers are accepted.
    #[must_use]
    pub const fn is_whole(self) -> bool {
        matches!(self, Self::Integer | Self::Choice(_))
    }
}

/// The names of a curve setting's options, in the order of [`crate::Curve::index`].
const CURVES: &[&str] = &["Linear", "Exponential"];

/// Which part of the sound a setting shapes, for grouping controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Level and place in the stereo image.
    Mix,
    /// The wavetable position and how the morph envelope moves it.
    Wave,
    /// The envelope that moves the wavetable position.
    MorphEnvelope,
    /// The low-frequency oscillator on the wavetable position.
    Lfo,
    /// The loudness envelope.
    Amplitude,
}

impl Group {
    /// Every group, in the order the editor shows its modules.
    pub const ALL: [Self; 5] = [Self::Mix, Self::Wave, Self::Lfo, Self::Amplitude, Self::MorphEnvelope];

    /// A stable name for code and storage.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Mix => "mix",
            Self::Wave => "wave",
            Self::MorphEnvelope => "morph_envelope",
            Self::Lfo => "lfo",
            Self::Amplitude => "amplitude",
        }
    }

    /// What a person reads as the module's title.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mix => "Output",
            Self::Wave => "Wave",
            Self::MorphEnvelope => "Wavetable envelope",
            Self::Lfo => "LFO",
            Self::Amplitude => "Loudness envelope",
        }
    }
}

/// One setting of a patch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSpec {
    /// Its number in the C ABI. Never reused or renumbered.
    pub id: u32,
    /// A stable name for code and storage.
    pub key: &'static str,
    /// What a person reads.
    pub label: &'static str,
    /// Its unit, or empty.
    pub unit: &'static str,
    /// The lowest value accepted.
    pub min: f32,
    /// The highest value accepted.
    pub max: f32,
    /// How a control moves through the range.
    pub scale: Scale,
    /// What it shapes.
    pub group: Group,
}

const fn spec(
    (id, key, label): (u32, &'static str, &'static str),
    unit: &'static str,
    (min, max): (f32, f32),
    scale: Scale,
    group: Group,
) -> ParamSpec {
    ParamSpec {
        id,
        key,
        label,
        unit,
        min,
        max,
        scale,
        group,
    }
}

/// Every patch setting, by number.
pub const PATCH_PARAMS: [ParamSpec; 16] = [
    spec((0, "gain", "Gain"), "", (0.0, 2.0), Scale::Linear, Group::Mix),
    spec((1, "pan", "Pan"), "", (-1.0, 1.0), Scale::Linear, Group::Mix),
    spec((2, "morph", "Wavetable"), "", (0.0, 3.0), Scale::Linear, Group::Wave),
    spec(
        (3, "morph_depth", "Envelope depth"),
        "",
        (-3.0, 3.0),
        Scale::Linear,
        Group::Wave,
    ),
    spec(
        (4, "morph_attack", "Attack"),
        "s",
        (0.001, 2.0),
        Scale::Logarithmic,
        Group::MorphEnvelope,
    ),
    spec(
        (5, "morph_decay", "Decay"),
        "s",
        (0.001, 5.0),
        Scale::Logarithmic,
        Group::MorphEnvelope,
    ),
    spec(
        (6, "morph_sustain", "Sustain"),
        "",
        (0.0, 1.0),
        Scale::Linear,
        Group::MorphEnvelope,
    ),
    spec(
        (7, "morph_release", "Release"),
        "s",
        (0.001, 5.0),
        Scale::Logarithmic,
        Group::MorphEnvelope,
    ),
    spec((8, "lfo_rate", "Rate"), "Hz", (0.1, 20.0), Scale::Logarithmic, Group::Lfo),
    spec((9, "lfo_depth", "Depth"), "", (0.0, 1.5), Scale::Linear, Group::Lfo),
    spec(
        (10, "amp_attack", "Attack"),
        "s",
        (0.001, 2.0),
        Scale::Logarithmic,
        Group::Amplitude,
    ),
    spec(
        (11, "amp_decay", "Decay"),
        "s",
        (0.001, 5.0),
        Scale::Logarithmic,
        Group::Amplitude,
    ),
    spec(
        (12, "amp_sustain", "Sustain"),
        "",
        (0.0, 1.0),
        Scale::Linear,
        Group::Amplitude,
    ),
    spec(
        (13, "amp_release", "Release"),
        "s",
        (0.005, 5.0),
        Scale::Logarithmic,
        Group::Amplitude,
    ),
    spec(
        (14, "amp_curve", "Curve"),
        "",
        (0.0, 1.0),
        Scale::Choice(CURVES),
        Group::Amplitude,
    ),
    spec(
        (15, "morph_curve", "Curve"),
        "",
        (0.0, 1.0),
        Scale::Choice(CURVES),
        Group::MorphEnvelope,
    ),
];

impl ParamSpec {
    /// `true` if `value` is finite, inside the range, and whole if the setting takes only whole numbers.
    #[must_use]
    pub fn accepts(&self, value: f32) -> bool {
        value.is_finite()
            && (self.min..=self.max).contains(&value)
            && (!self.scale.is_whole() || libm::floorf(value).to_bits() == value.to_bits())
    }
}

/// The setting with number `id`, if there is one.
#[must_use]
pub fn param(id: u32) -> Option<&'static ParamSpec> {
    PATCH_PARAMS.iter().find(|spec| spec.id == id)
}

impl Patch {
    /// The value of setting `id`, or `None` for an unknown number.
    #[must_use]
    pub const fn get(&self, id: u32) -> Option<f32> {
        let voice = &self.voice;
        Some(match id {
            0 => self.gain,
            1 => self.pan,
            2 => voice.morph,
            3 => voice.morph_depth,
            4 => voice.morph_envelope.attack_seconds,
            5 => voice.morph_envelope.decay_seconds,
            6 => voice.morph_envelope.sustain,
            7 => voice.morph_envelope.release_seconds,
            8 => voice.lfo_rate_hz,
            9 => voice.lfo_depth,
            10 => voice.amplitude.attack_seconds,
            11 => voice.amplitude.decay_seconds,
            12 => voice.amplitude.sustain,
            13 => voice.amplitude.release_seconds,
            14 => voice.amplitude.curve.value(),
            15 => voice.morph_envelope.curve.value(),
            _ => return None,
        })
    }

    /// This patch with setting `id` set to `value`.
    ///
    /// # Errors
    ///
    /// [`InvalidPatch`] for an unknown number, or a value that is not finite or is outside the
    /// setting's range.
    pub fn with(mut self, id: u32, value: f32) -> Result<Self, InvalidPatch> {
        let spec = param(id).ok_or(InvalidPatch)?;
        if !spec.accepts(value) {
            return Err(InvalidPatch);
        }
        let voice = &mut self.voice;
        let slot = match id {
            14 => {
                voice.amplitude.curve = Curve::from_value(value);
                return Ok(self);
            }
            15 => {
                voice.morph_envelope.curve = Curve::from_value(value);
                return Ok(self);
            }
            0 => &mut self.gain,
            1 => &mut self.pan,
            2 => &mut voice.morph,
            3 => &mut voice.morph_depth,
            4 => &mut voice.morph_envelope.attack_seconds,
            5 => &mut voice.morph_envelope.decay_seconds,
            6 => &mut voice.morph_envelope.sustain,
            7 => &mut voice.morph_envelope.release_seconds,
            8 => &mut voice.lfo_rate_hz,
            9 => &mut voice.lfo_depth,
            10 => &mut voice.amplitude.attack_seconds,
            11 => &mut voice.amplitude.decay_seconds,
            12 => &mut voice.amplitude.sustain,
            13 => &mut voice.amplitude.release_seconds,
            _ => return Err(InvalidPatch),
        };
        *slot = value;
        Ok(self)
    }
}

/// Upper bound on voice-steal crossfade duration in seconds.
const MAX_STEAL_FADE_SECONDS: f32 = 1.0;

impl Patch {
    /// `Ok` if every setting (including `voice.steal_fade_seconds`) is finite and in range.
    ///
    /// # Errors
    ///
    /// [`InvalidPatch`] otherwise.
    pub fn validate(&self) -> Result<(), InvalidPatch> {
        let params_ok = PATCH_PARAMS
            .iter()
            .all(|spec| self.get(spec.id).is_some_and(|value| spec.accepts(value)));
        let steal = self.voice.steal_fade_seconds;
        let steal_ok = steal.is_finite() && (0.0..=MAX_STEAL_FADE_SECONDS).contains(&steal);
        if params_ok && steal_ok { Ok(()) } else { Err(InvalidPatch) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_unique_and_in_order_and_ranges_are_sound() {
        for (position, spec) in PATCH_PARAMS.iter().enumerate() {
            assert_eq!(usize::try_from(spec.id).unwrap(), position, "{}", spec.key);
            assert!(spec.min < spec.max, "{}", spec.key);
            if spec.scale == Scale::Logarithmic {
                assert!(spec.min > 0.0, "{}: a logarithmic range must be positive", spec.key);
            }
        }
        let mut keys: alloc::vec::Vec<&str> = PATCH_PARAMS.iter().map(|spec| spec.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), PATCH_PARAMS.len());
    }

    #[test]
    fn the_default_patch_is_inside_every_range() {
        let patch = Patch::default();
        for spec in &PATCH_PARAMS {
            let value = patch.get(spec.id).unwrap();
            assert!((spec.min..=spec.max).contains(&value), "{} = {value}", spec.key);
        }
        assert_eq!(patch.validate(), Ok(()));
    }

    #[test]
    fn a_choice_takes_only_whole_numbers_in_range_and_names_every_option() {
        for (spec, labels) in PATCH_PARAMS.iter().filter_map(|spec| match spec.scale {
            Scale::Choice(labels) => Some((spec, labels)),
            Scale::Linear | Scale::Logarithmic | Scale::Integer => None,
        }) {
            assert_eq!(f32::from(u8::try_from(labels.len()).unwrap()) - 1.0, spec.max, "{}", spec.key);
            assert_eq!(spec.min, 0.0, "{}", spec.key);
            for bad in [-1.0, 0.5, 0.999, 1.5, 2.0, f32::NAN, f32::INFINITY] {
                assert!(Patch::default().with(spec.id, bad).is_err(), "{} = {bad}", spec.key);
            }
            for whole in [0.0, 1.0] {
                assert_eq!(Patch::default().with(spec.id, whole).unwrap().get(spec.id), Some(whole));
            }
        }
    }

    #[test]
    fn steal_fade_seconds_is_validated() {
        for bad in [-0.001, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.5] {
            let mut patch = Patch::default();
            patch.voice.steal_fade_seconds = bad;
            assert_eq!(patch.validate(), Err(InvalidPatch), "expected rejection for {bad}");
        }
        let mut zero = Patch::default();
        zero.voice.steal_fade_seconds = 0.0;
        assert_eq!(zero.validate(), Ok(()));
    }

    #[test]
    fn every_setting_reads_back_what_was_set_and_refuses_what_is_out_of_range() {
        mt_proptest::check!(
            "patch_params_set_get_and_range",
            |source| {
                let id = u32::try_from(source.usize_in(0, PATCH_PARAMS.len())).unwrap_or(0);
                // Values from well below to well above every range, plus NaN and infinities.
                let pick = source.usize_in(0, 1002);
                (id, pick)
            },
            |(id, pick)| {
                let value = match pick {
                    1000 => f32::NAN,
                    1001 => f32::INFINITY,
                    1002 => f32::NEG_INFINITY,
                    _ => f32::from(u16::try_from(*pick).unwrap_or(0)) / 100.0 - 5.0,
                };
                let accepted = param(*id).is_some_and(|spec| spec.accepts(value));
                match Patch::default().with(*id, value) {
                    Ok(patch) => accepted && patch.get(*id) == Some(value),
                    Err(InvalidPatch) => !accepted,
                }
            }
        );
    }
}
