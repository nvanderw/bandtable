//! The reverb's settings, as a table like the patches' (`crate::patch::PATCH_PARAMS`): the C ABI
//! sets them by number (`synth_set_reverb`), and `cargo xtask codegen` writes the table and the
//! presets for the page.

use core::fmt;

use crate::patch::{Group, ParamSpec, Scale};

/// A reverb setting out of range or not finite: nothing was changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidReverb;

impl fmt::Display for InvalidReverb {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a reverb setting is out of range or not finite")
    }
}

impl core::error::Error for InvalidReverb {}

/// The reverb's settings (a raw input specification validated at the `Synth::set_reverb` /
/// `ReverbSettings::validate` boundary).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbSettings {
    /// Whether it is heard. Switching ramps the wet level, so it never clicks.
    pub enabled: bool,
    /// How loud the reverb is next to the dry sound, 0 to 1.
    pub wet: f32,
    /// Seconds for the low frequencies to die away by 60 dB.
    pub decay_low: f32,
    /// Seconds for the high frequencies to die away by 60 dB (at most `decay_low`; a longer value
    /// acts as `decay_low`).
    pub decay_high: f32,
    /// Seconds before the first reflection.
    pub pre_delay: f32,
    /// Scales every delay line: a bigger room has longer paths between its walls.
    pub size: f32,
}

/// A large stone church, as the "Church" switch on the page turns on.
///
/// Measured reverberation in churches spans a wide range: Martellotta and colleagues report a
/// mid-frequency T30 of 7.1 s in St Peter's, Rome (J. Sound Vib., 2016, the four Papal
/// Basilicas), and Cirillo & Martellotta survey smaller Italian churches (J. Acoust. Soc. Am.
/// 118(1), 2005). 4.5 s in the bass falling to 2.5 s in the treble is a large church, short of
/// the largest basilicas, with a darker tail than a hall.
pub(crate) const CHURCH: ReverbSettings = ReverbSettings {
    enabled: true,
    wet: 0.35,
    decay_low: 4.5,
    decay_high: 2.5,
    pre_delay: 0.035,
    size: 1.3,
};

/// A small room: short, close and light.
pub(crate) const ROOM: ReverbSettings = ReverbSettings {
    enabled: true,
    wet: 0.2,
    decay_low: 0.8,
    decay_high: 0.5,
    pre_delay: 0.008,
    size: 0.6,
};

impl Default for ReverbSettings {
    /// Off, with the church's sound ready for when it is switched on.
    fn default() -> Self {
        Self {
            enabled: false,
            ..CHURCH
        }
    }
}

/// A named reverb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbPreset {
    /// What the menu says.
    pub name: &'static str,
    /// The settings.
    pub settings: ReverbSettings,
}

/// The named reverbs.
pub const REVERB_PRESETS: [ReverbPreset; 2] = [
    ReverbPreset {
        name: "Church",
        settings: CHURCH,
    },
    ReverbPreset {
        name: "Room",
        settings: ROOM,
    },
];

const fn spec(
    (id, key, label): (u32, &'static str, &'static str),
    unit: &'static str,
    (min, max): (f32, f32),
    scale: Scale,
) -> ParamSpec {
    ParamSpec {
        id,
        key,
        label,
        unit,
        min,
        max,
        scale,
        group: Group::Mix,
    }
}

/// Upper bound on pre-delay in seconds, shared by parameter validation and buffer sizing.
pub(super) const MAX_PRE_DELAY_SECONDS: f32 = 0.1;

/// Upper bound on room size scaling, shared by parameter validation and delay-line sizing.
pub(super) const MAX_ROOM_SIZE: f32 = 1.5;

/// Every reverb setting, by number. `enabled` is 0 (off) or 1 (on).
pub const REVERB_PARAMS: [ParamSpec; 6] = [
    spec((0, "enabled", "On"), "", (0.0, 1.0), Scale::Linear),
    spec((1, "wet", "Level"), "", (0.0, 1.0), Scale::Linear),
    spec((2, "decay_low", "Decay (low)"), "s", (0.2, 10.0), Scale::Logarithmic),
    spec((3, "decay_high", "Decay (high)"), "s", (0.1, 10.0), Scale::Logarithmic),
    spec(
        (4, "pre_delay", "Pre-delay"),
        "s",
        (0.0, MAX_PRE_DELAY_SECONDS),
        Scale::Linear,
    ),
    spec((5, "size", "Size"), "", (0.5, MAX_ROOM_SIZE), Scale::Linear),
];

impl ReverbSettings {
    /// The value of setting `id`, or `None` for an unknown number.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<f32> {
        Some(match id {
            0 => f32::from(u8::from(self.enabled)),
            1 => self.wet,
            2 => self.decay_low,
            3 => self.decay_high,
            4 => self.pre_delay,
            5 => self.size,
            _ => return None,
        })
    }

    /// These settings with setting `id` set to `value` (for `enabled`, anything above 0.5 is on).
    ///
    /// # Errors
    ///
    /// [`InvalidReverb`] for an unknown number, or a value not finite or out of range.
    pub fn with(mut self, id: u32, value: f32) -> Result<Self, InvalidReverb> {
        let spec = REVERB_PARAMS.iter().find(|spec| spec.id == id).ok_or(InvalidReverb)?;
        if !value.is_finite() || value < spec.min || value > spec.max {
            return Err(InvalidReverb);
        }
        match id {
            0 => self.enabled = value > 0.5,
            1 => self.wet = value,
            2 => self.decay_low = value,
            3 => self.decay_high = value,
            4 => self.pre_delay = value,
            5 => self.size = value,
            _ => return Err(InvalidReverb),
        }
        Ok(self)
    }

    /// `Ok` if every setting is finite and in range.
    ///
    /// # Errors
    ///
    /// [`InvalidReverb`] otherwise.
    pub fn validate(&self) -> Result<(), InvalidReverb> {
        let ok = REVERB_PARAMS.iter().all(|spec| {
            self.get(spec.id)
                .is_some_and(|value| value.is_finite() && (spec.min..=spec.max).contains(&value))
        });
        if ok { Ok(()) } else { Err(InvalidReverb) }
    }
}
