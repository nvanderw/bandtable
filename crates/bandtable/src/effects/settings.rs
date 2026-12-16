//! The chorus's and the delay's settings, as a table like the patches' and the reverb's: the C ABI
//! sets them by number (`synth_set_effect`), and `cargo xtask codegen` writes the table for the page.

use core::fmt;

use crate::patch::{Group, ParamSpec, Scale};

/// An effect setting out of range, not finite, or not whole where it must be: nothing changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidEffect;

impl fmt::Display for InvalidEffect {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an effect setting is out of range or not valid")
    }
}

impl core::error::Error for InvalidEffect {}

/// One note value of the delay: its name, and its length in quarter notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DelayNote {
    /// What a person reads.
    pub label: &'static str,
    /// How many quarter notes it lasts: 1 for a quarter, 0.75 for a dotted eighth.
    pub quarters: f32,
}

/// The delay's note values, shortest first, in the order of the `delay_note` choice.
pub const DELAY_NOTES: [DelayNote; 12] = [
    note("1/32", 0.125),
    note("1/16 triplet", 1.0 / 6.0),
    note("1/16", 0.25),
    note("1/8 triplet", 1.0 / 3.0),
    note("1/16 dotted", 0.375),
    note("1/8", 0.5),
    note("1/4 triplet", 2.0 / 3.0),
    note("1/8 dotted", 0.75),
    note("1/4", 1.0),
    note("1/2 triplet", 4.0 / 3.0),
    note("1/4 dotted", 1.5),
    note("1/2", 2.0),
];

const fn note(label: &'static str, quarters: f32) -> DelayNote {
    DelayNote { label, quarters }
}

/// The names of [`DELAY_NOTES`], for the choice setting.
const DELAY_NOTE_LABELS: &[&str] = &[
    "1/32",
    "1/16 triplet",
    "1/16",
    "1/8 triplet",
    "1/16 dotted",
    "1/8",
    "1/4 triplet",
    "1/8 dotted",
    "1/4",
    "1/2 triplet",
    "1/4 dotted",
    "1/2",
];

/// The names of the two ping-pong options.
const PING_PONG: &[&str] = &["Off", "On"];

/// The delay time's default: a dotted eighth.
pub(crate) const DEFAULT_NOTE: usize = 7;

/// The chorus's and the delay's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectSettings {
    /// The chorus's sweep, in hertz.
    pub chorus_rate_hz: f32,
    /// How far the chorus sweeps its delays, 0 to 1.
    pub chorus_depth: f32,
    /// How loud the chorus is when it returns into the mix, 0 to 1.
    pub chorus_level: f32,
    /// The delay's note value: an index into [`DELAY_NOTES`].
    pub delay_note: usize,
    /// How much of each echo returns, below 1 so the echoes always die away.
    pub delay_feedback: f32,
    /// The cutoff of the low-pass in the delay's feedback, in hertz.
    pub delay_tone_hz: f32,
    /// Whether the echoes bounce between the channels.
    pub delay_ping_pong: bool,
    /// How loud the echoes are when they return into the mix, 0 to 1.
    pub delay_level: f32,
}

impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            chorus_rate_hz: 0.8,
            chorus_depth: 0.5,
            chorus_level: 0.5,
            delay_note: DEFAULT_NOTE,
            delay_feedback: 0.35,
            delay_tone_hz: 6000.0,
            delay_ping_pong: false,
            delay_level: 0.5,
        }
    }
}

const fn spec(
    (id, key, label): (u32, &'static str, &'static str),
    unit: &'static str,
    (min, max): (f32, f32),
    (scale, group): (Scale, Group),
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

/// Every effect setting, by number.
pub const EFFECT_PARAMS: [ParamSpec; 8] = [
    spec(
        (0, "chorus_rate", "Rate"),
        "Hz",
        (0.1, 8.0),
        (Scale::Logarithmic, Group::Chorus),
    ),
    spec((1, "chorus_depth", "Depth"), "", (0.0, 1.0), (Scale::Linear, Group::Chorus)),
    spec((2, "chorus_level", "Level"), "", (0.0, 1.0), (Scale::Linear, Group::Chorus)),
    spec(
        (3, "delay_note", "Time"),
        "",
        (0.0, 11.0),
        (Scale::Choice(DELAY_NOTE_LABELS), Group::Delay),
    ),
    spec(
        (4, "delay_feedback", "Feedback"),
        "",
        (0.0, 0.95),
        (Scale::Linear, Group::Delay),
    ),
    spec(
        (5, "delay_tone", "Tone"),
        "Hz",
        (500.0, 20_000.0),
        (Scale::Logarithmic, Group::Delay),
    ),
    spec(
        (6, "delay_ping_pong", "Ping-pong"),
        "",
        (0.0, 1.0),
        (Scale::Choice(PING_PONG), Group::Delay),
    ),
    spec((7, "delay_level", "Level"), "", (0.0, 1.0), (Scale::Linear, Group::Delay)),
];

impl EffectSettings {
    /// The value of setting `id`, or `None` for an unknown number.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<f32> {
        Some(match id {
            0 => self.chorus_rate_hz,
            1 => self.chorus_depth,
            2 => self.chorus_level,
            3 => whole(self.delay_note),
            4 => self.delay_feedback,
            5 => self.delay_tone_hz,
            6 => f32::from(u8::from(self.delay_ping_pong)),
            7 => self.delay_level,
            _ => return None,
        })
    }

    /// These settings with setting `id` set to `value`.
    ///
    /// # Errors
    ///
    /// [`InvalidEffect`] for an unknown number, or a value that is not finite, outside the setting's
    /// range, or not whole for a choice.
    pub fn with(mut self, id: u32, value: f32) -> Result<Self, InvalidEffect> {
        let spec = EFFECT_PARAMS.iter().find(|spec| spec.id == id).ok_or(InvalidEffect)?;
        if !spec.accepts(value) {
            return Err(InvalidEffect);
        }
        match id {
            0 => self.chorus_rate_hz = value,
            1 => self.chorus_depth = value,
            2 => self.chorus_level = value,
            3 => self.delay_note = index(value),
            4 => self.delay_feedback = value,
            5 => self.delay_tone_hz = value,
            6 => self.delay_ping_pong = value > 0.5,
            7 => self.delay_level = value,
            _ => return Err(InvalidEffect),
        }
        Ok(self)
    }

    /// `Ok` if every setting is in range.
    ///
    /// # Errors
    ///
    /// [`InvalidEffect`] otherwise.
    pub fn validate(&self) -> Result<(), InvalidEffect> {
        let all = EFFECT_PARAMS
            .iter()
            .all(|spec| self.get(spec.id).is_some_and(|value| spec.accepts(value)));
        if all { Ok(()) } else { Err(InvalidEffect) }
    }

    /// The delay's note value in quarter notes.
    #[must_use]
    pub fn delay_quarters(&self) -> f32 {
        DELAY_NOTES.get(self.delay_note).map_or(1.0, |note| note.quarters)
    }
}

/// A small whole number as the `f32` the table holds.
fn whole(value: usize) -> f32 {
    f32::from(u8::try_from(value).unwrap_or(u8::MAX))
}

/// The index a whole-number value names (the table accepts only whole numbers in range).
fn index(value: f32) -> usize {
    DELAY_NOTES
        .iter()
        .enumerate()
        .find(|(position, _)| whole(*position) + 0.5 > value)
        .map_or(DEFAULT_NOTE, |(position, _)| position)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_numbered_in_order_and_the_defaults_are_inside_every_range() {
        let defaults = EffectSettings::default();
        for (position, spec) in EFFECT_PARAMS.iter().enumerate() {
            assert_eq!(usize::try_from(spec.id).unwrap(), position, "{}", spec.key);
            assert!(spec.accepts(defaults.get(spec.id).unwrap()), "{}", spec.key);
        }
        assert_eq!(DELAY_NOTES.len(), DELAY_NOTE_LABELS.len());
        for (note, label) in DELAY_NOTES.iter().zip(DELAY_NOTE_LABELS) {
            assert_eq!(note.label, *label);
        }
        assert!(DELAY_NOTES.windows(2).all(|pair| pair[0].quarters < pair[1].quarters));
    }

    #[test]
    fn a_setting_reads_back_and_a_bad_value_changes_nothing() {
        bandtable_proptest::check_all!(
            "effect_settings_set_get_and_range",
            |source| (source.usize_in(0, 8), source.usize_in(0, 1002)),
            |&(id, pick)| {
                let id = u32::try_from(id).unwrap_or(0);
                let value = match pick {
                    1000 => f32::NAN,
                    1001 => f32::INFINITY,
                    1002 => f32::NEG_INFINITY,
                    _ => f32::from(u16::try_from(pick).unwrap_or(0)) / 40.0 - 2.0,
                };
                let accepted = EFFECT_PARAMS
                    .iter()
                    .find(|spec| spec.id == id)
                    .is_some_and(|spec| spec.accepts(value));
                match EffectSettings::default().with(id, value) {
                    Ok(settings) => accepted && settings.get(id) == Some(value),
                    Err(InvalidEffect) => !accepted,
                }
            }
        );
    }
}
