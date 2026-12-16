//! What a patch setting is: its number, name, unit, range and scale, and the groups they form.
//!
//! The table (`table.rs`) is the one place a patch setting is described. The synth validates
//! against it, the C ABI addresses settings by its numbers (`synth_set_param`), and `cargo xtask
//! codegen` writes it to `web/src/generated/synth_params.ts`, so the page builds its controls from
//! it and never hand-writes a copy (docs/workspace.md).

use super::table::PATCH_PARAMS;

/// How a control should move through a range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// Evenly.
    Linear,
    /// By ratios, for times and rates that span decades.
    Logarithmic,
    /// Evenly in the signed square root of a value from −1 to 1, so that small amounts (a vibrato)
    /// get most of a control's travel.
    Bipolar,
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

/// Which part of the sound a setting shapes, for grouping controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Gain, pan and the effect sends: a voice's mixer strip.
    Mix,
    /// The wavetable position, the pulse width and the noise.
    Wave,
    /// The output level, which the envelopes routed to it move.
    Level,
    /// The FM pair: a sine phase-modulated by a sine, mixed with the wavetable oscillator.
    Fm,
    /// The resonant filter.
    Filter,
    /// The copies of a note: how many, how far apart in pitch, how wide.
    Unison,
    /// The modulation slots.
    Modulation,
    /// Envelope 1.
    Eg1,
    /// Envelope 2.
    Eg2,
    /// Envelope 3.
    Eg3,
    /// Envelope 4.
    Eg4,
    /// LFO 1.
    Lfo1,
    /// LFO 2.
    Lfo2,
    /// LFO 3.
    Lfo3,
    /// LFO 4.
    Lfo4,
    /// The chorus (an effect, not a voice's setting).
    Chorus,
    /// The delay (an effect, not a voice's setting).
    Delay,
}

impl Group {
    /// Every group, in the order the editor shows its modules.
    pub const ALL: [Self; 17] = [
        Self::Mix,
        Self::Wave,
        Self::Fm,
        Self::Level,
        Self::Unison,
        Self::Filter,
        Self::Eg1,
        Self::Eg2,
        Self::Eg3,
        Self::Eg4,
        Self::Lfo1,
        Self::Lfo2,
        Self::Lfo3,
        Self::Lfo4,
        Self::Modulation,
        Self::Chorus,
        Self::Delay,
    ];

    /// A stable name for code and storage.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Mix => "mix",
            Self::Wave => "wave",
            Self::Level => "level",
            Self::Fm => "fm",
            Self::Filter => "filter",
            Self::Unison => "unison",
            Self::Modulation => "modulation",
            Self::Eg1 => "eg1",
            Self::Eg2 => "eg2",
            Self::Eg3 => "eg3",
            Self::Eg4 => "eg4",
            Self::Lfo1 => "lfo1",
            Self::Lfo2 => "lfo2",
            Self::Lfo3 => "lfo3",
            Self::Lfo4 => "lfo4",
            Self::Chorus => "chorus",
            Self::Delay => "delay",
        }
    }

    /// What a person reads as the module's title.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mix => "Output",
            Self::Wave => "Wave",
            Self::Level => "Level",
            Self::Fm => "FM",
            Self::Filter => "Filter",
            Self::Unison => "Unison and glide",
            Self::Modulation => "Modulation",
            Self::Eg1 => "Envelope 1",
            Self::Eg2 => "Envelope 2",
            Self::Eg3 => "Envelope 3",
            Self::Eg4 => "Envelope 4",
            Self::Lfo1 => "LFO 1",
            Self::Lfo2 => "LFO 2",
            Self::Lfo3 => "LFO 3",
            Self::Lfo4 => "LFO 4",
            Self::Chorus => "Chorus",
            Self::Delay => "Delay",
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::{InvalidPatch, Patch};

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
            Scale::Linear | Scale::Logarithmic | Scale::Bipolar | Scale::Integer => None,
        }) {
            assert_eq!(f32::from(u8::try_from(labels.len()).unwrap()) - 1.0, spec.max, "{}", spec.key);
            assert_eq!(spec.min, 0.0, "{}", spec.key);
            for bad in [-1.0, 0.5, 0.999, spec.max + 0.5, spec.max + 1.0, f32::NAN, f32::INFINITY] {
                assert!(Patch::default().with(spec.id, bad).is_err(), "{} = {bad}", spec.key);
            }
            for index in 0..labels.len() {
                let whole = f32::from(u8::try_from(index).unwrap());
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
        bandtable_proptest::check_all!(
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
