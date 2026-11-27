//! Patches: the per-sound settings a note is played with (plans/player.md, P.6 and P.7).
//!
//! The synth holds a fixed table of [`PATCH_COUNT`] patches, allocated in `Synth::new`, and each
//! note names one ([`PatchId`]). A host gives each musical voice its own patch, so voices can be
//! balanced, panned and (P.7) voiced independently while the voice pool stays shared.
//!
//! **Pan law.** Constant power: a pan `p` in [−1, 1] maps to the angle θ = (p + 1)·π/4, and the
//! gains are cos θ (left) and sin θ (right), so `left² + right² = 1` everywhere and a centred
//! voice is −3 dB in each channel. The gains are computed when a pan is set, never per sample.
//!
//! **No zipper noise.** A change to a patch's gain or pan does not jump: each patch keeps the
//! gains it is currently playing at and moves them toward the new target over about
//! [`SMOOTHING_SECONDS`], ramping linearly within each rendered block (docs/synth.md).

mod params;
mod presets;

use core::fmt;

pub use params::{Group, PATCH_PARAMS, ParamSpec, Scale, param};
pub use presets::{PRESETS, Preset};

use crate::voice::{DEFAULT_VOICE, VoiceConfig};

/// How many patches the synth holds.
pub const PATCH_COUNT: usize = 16;

/// Roughly how long a gain or pan change takes to settle, in seconds.
pub const SMOOTHING_SECONDS: f32 = 0.005;

/// The highest patch gain (+6 dB).
pub const MAX_PATCH_GAIN: f32 = 2.0;

/// Which patch a note plays with: an index below [`PATCH_COUNT`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PatchId(u8);

impl PatchId {
    /// The first patch, the one every note uses unless told otherwise.
    pub const FIRST: Self = Self(0);

    /// The patch with this index, or `None` if it is not below [`PATCH_COUNT`].
    #[must_use]
    pub fn new(index: u32) -> Option<Self> {
        let index = u8::try_from(index).ok()?;
        (usize::from(index) < PATCH_COUNT).then_some(Self(index))
    }

    /// The index.
    #[must_use]
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// The settings of one patch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    /// A gain on the patch's notes, 0 to [`MAX_PATCH_GAIN`]; 0 mutes it.
    pub gain: f32,
    /// Its place in the stereo image, −1 (left) to 1 (right).
    pub pan: f32,
    /// The sound of its notes.
    pub voice: VoiceConfig,
}

impl Default for Patch {
    /// Unity gain, centred, the default sound.
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: 0.0,
            voice: DEFAULT_VOICE,
        }
    }
}

/// A patch setting that is out of range or not finite: nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidPatch;

impl fmt::Display for InvalidPatch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a patch setting is out of range or not finite")
    }
}

impl core::error::Error for InvalidPatch {}

impl Patch {
    /// `Ok` if every setting is finite and in range.
    ///
    /// # Errors
    ///
    /// [`InvalidPatch`] otherwise.
    pub fn validate(&self) -> Result<(), InvalidPatch> {
        let in_range = PATCH_PARAMS.iter().all(|spec| {
            self.get(spec.id)
                .is_some_and(|value| value.is_finite() && (spec.min..=spec.max).contains(&value))
        });
        if in_range { Ok(()) } else { Err(InvalidPatch) }
    }

    /// The gains of the left and right channel: the pan law times the patch gain.
    #[must_use]
    pub fn channel_gains(&self) -> [f32; 2] {
        let [left, right] = pan_gains(self.pan);
        [left * self.gain, right * self.gain]
    }
}

/// The constant-power pan law: `[cos θ, sin θ]` with θ = (p + 1)·π/4, `p` clamped to [−1, 1].
#[must_use]
pub fn pan_gains(pan: f32) -> [f32; 2] {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * core::f32::consts::FRAC_PI_4;
    [libm::cosf(angle), libm::sinf(angle)]
}

/// The patches, and a version of each that changes whenever it does, so a voice reconfigures its
/// envelopes only when its patch actually changed (reconfiguring every block would bend a linear
/// decay into a curve).
#[derive(Clone, Copy, Debug)]
pub(crate) struct PatchTable {
    patches: [Patch; PATCH_COUNT],
    versions: [u32; PATCH_COUNT],
}

impl PatchTable {
    /// Every patch set to `initial`.
    pub(crate) const fn new(initial: Patch) -> Self {
        Self {
            patches: [initial; PATCH_COUNT],
            versions: [0; PATCH_COUNT],
        }
    }

    /// A patch, or the default for an index out of range (which `PatchId` prevents).
    pub(crate) fn get(&self, id: PatchId) -> Patch {
        self.patches.get(id.index()).copied().unwrap_or_default()
    }

    /// A patch's version.
    pub(crate) fn version(&self, id: PatchId) -> u32 {
        self.versions.get(id.index()).copied().unwrap_or(0)
    }

    /// Replaces a patch and moves its version on.
    pub(crate) fn set(&mut self, id: PatchId, patch: Patch) {
        if let (Some(slot), Some(version)) = (
            self.patches.get_mut(id.index()),
            self.versions.get_mut(id.index()),
        ) {
            *slot = patch;
            *version = version.wrapping_add(1);
        }
    }
}

/// The channel gains a patch is playing at, moving toward its target without a jump.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Smoothed {
    current: [f32; 2],
    target: [f32; 2],
}

impl Smoothed {
    /// At rest on `gains`.
    pub(crate) const fn at(gains: [f32; 2]) -> Self {
        Self {
            current: gains,
            target: gains,
        }
    }

    /// Aims at new gains; the current ones move there over the next blocks.
    pub(crate) const fn aim(&mut self, gains: [f32; 2]) {
        self.target = gains;
    }

    /// Jumps to the target (the stop button: nothing sounds, so nothing can click).
    pub(crate) const fn settle(&mut self) {
        self.current = self.target;
    }

    /// The gains at the start and end of a block of `fraction` of the smoothing time (clamped to
    /// 1), and moves to the end. A block's gains are ramped linearly between the two.
    pub(crate) fn advance(&mut self, fraction: f32) -> ([f32; 2], [f32; 2]) {
        let step = fraction.clamp(0.0, 1.0);
        let start = self.current;
        let [left, right] = self.current;
        let [aim_left, aim_right] = self.target;
        self.current = [
            left + (aim_left - left) * step,
            right + (aim_right - right) * step,
        ];
        (start, self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pan_law_keeps_power_constant_and_centre_is_equal() {
        mt_proptest::check!(
            "synth_pan_constant_power",
            |source| f32::from(i16::try_from(source.i32_in(-1000, 1000)).unwrap_or(0)) / 1000.0,
            |pan| {
                let [left, right] = pan_gains(*pan);
                (left.mul_add(left, right * right) - 1.0).abs() < 1e-6
                    && left >= -1e-7
                    && right >= -1e-7
            }
        );
        let [left, right] = pan_gains(0.0);
        assert_eq!(left.to_bits(), right.to_bits());
        let [hard_left, silent] = pan_gains(-1.0);
        assert!((hard_left - 1.0).abs() < 1e-7 && silent.abs() < 1e-7);
    }

    #[test]
    fn patch_ids_stop_at_the_table_size_and_settings_are_validated() {
        assert_eq!(PatchId::new(15).map(PatchId::index), Some(15));
        assert_eq!(PatchId::new(16), None);
        assert_eq!(PatchId::new(u32::MAX), None);
        assert_eq!(Patch::default().validate(), Ok(()));
        let mixed = |gain, pan| Patch {
            gain,
            pan,
            ..Patch::default()
        };
        let mut slow_attack = Patch::default();
        slow_attack.voice.amplitude.attack_seconds = 9.0;
        for bad in [
            mixed(-0.1, 0.0),
            mixed(2.5, 0.0),
            mixed(f32::NAN, 0.0),
            mixed(1.0, 1.5),
            mixed(1.0, f32::INFINITY),
            slow_attack,
        ] {
            assert_eq!(bad.validate(), Err(InvalidPatch), "{bad:?}");
        }
    }

    #[test]
    fn smoothing_moves_toward_the_target_without_overshoot_and_reaches_it() {
        let mut gains = Smoothed::at([1.0, 1.0]);
        gains.aim([0.0, 0.5]);
        let (start, partway) = gains.advance(0.25);
        assert_eq!(start, [1.0, 1.0]);
        assert!((partway[0] - 0.75).abs() < 1e-6 && (partway[1] - 0.875).abs() < 1e-6);
        let (_, there) = gains.advance(5.0);
        assert_eq!(there, [0.0, 0.5]);
    }
}
