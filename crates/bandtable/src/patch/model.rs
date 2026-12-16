//! Core patch identity, validated settings, constant-power pan law, and gain smoothing.

use core::fmt;

use crate::voice_config::{DEFAULT_VOICE, VoiceConfig};

/// How many patches the synth holds.
pub const PATCH_COUNT: usize = 16;

/// Roughly how long a gain or pan change takes to settle, in seconds.
pub const SMOOTHING_SECONDS: f32 = 0.005;

/// The highest patch gain (+6 dB).
pub const MAX_PATCH_GAIN: f32 = 2.0;

/// Which patch a note plays with: an index below [`PATCH_COUNT`].
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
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

    /// Maps any voice index onto a valid patch slot modulo [`PATCH_COUNT`].
    #[must_use]
    #[expect(clippy::as_conversions, reason = "PATCH_COUNT is 16, so voice & 0x0F is always in 0..16")]
    pub const fn wrapping_from(voice: u32) -> Self {
        const {
            assert!(PATCH_COUNT == 16);
        }
        Self((voice & 0x0F) as u8)
    }

    /// The index as `usize`.
    #[must_use]
    pub fn index(self) -> usize {
        usize::from(self.0)
    }

    /// The index as `u32`.
    #[must_use]
    pub fn get(self) -> u32 {
        u32::from(self.0)
    }
}

/// The settings of one patch (a raw input specification validated at the `Synth::set_patch` /
/// `Patch::validate` boundary).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    /// A gain on the patch's notes, 0 to [`MAX_PATCH_GAIN`]; 0 mutes it.
    pub gain: f32,
    /// Its place in the stereo image, −1 (left) to 1 (right).
    pub pan: f32,
    /// How much of its notes (after the gain and the pan) go to the chorus, 0 to 1.
    pub chorus_send: f32,
    /// How much of its notes (after the gain and the pan) go to the delay, 0 to 1.
    pub delay_send: f32,
    /// The sound of its notes.
    pub voice: VoiceConfig,
}

impl Default for Patch {
    /// Unity gain, centred, no sends, the default sound.
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: 0.0,
            chorus_send: 0.0,
            delay_send: 0.0,
            voice: DEFAULT_VOICE,
        }
    }
}

/// A patch setting that is out of range or not finite: nothing was changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidPatch;

impl fmt::Display for InvalidPatch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a patch setting is out of range or not finite")
    }
}

impl core::error::Error for InvalidPatch {}

impl Patch {
    /// The default patch with this sound.
    #[must_use]
    pub fn with_voice(voice: VoiceConfig) -> Self {
        Self {
            voice,
            ..Self::default()
        }
    }

    /// The gains of the left and right channel: the pan law times the patch gain.
    #[must_use]
    pub fn channel_gains(&self) -> [f32; 2] {
        let [left, right] = pan_gains(self.pan);
        [left * self.gain, right * self.gain]
    }

    /// The channel gains of the three buses a voice is mixed into: the dry mix, and the sends to
    /// the chorus and to the delay, which are taken after the gain and the pan (so muting a patch
    /// silences its sends too).
    #[must_use]
    pub fn bus_gains(&self) -> [[f32; 2]; 3] {
        let [left, right] = self.channel_gains();
        [
            [left, right],
            [left * self.chorus_send, right * self.chorus_send],
            [left * self.delay_send, right * self.delay_send],
        ]
    }
}

/// The constant-power pan law: `[cos θ, sin θ]` with θ = (p + 1)·π/4, `p` clamped to [−1, 1].
#[must_use]
pub fn pan_gains(pan: f32) -> [f32; 2] {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * core::f32::consts::FRAC_PI_4;
    [libm::cosf(angle), libm::sinf(angle)]
}

/// Start and end stereo channel gains for one patch across a rendered segment.
pub(crate) type GainRamp = ([f32; 2], [f32; 2]);

/// The ramps of a patch's three buses: the dry mix, the chorus send and the delay send.
pub(crate) type BusRamps = [GainRamp; 3];

/// The smoothed gains of a patch's three buses.
type BusGains = [Smoothed; 3];

/// A bus's smoothed gains at rest on these targets.
fn at_rest(targets: [[f32; 2]; 3]) -> BusGains {
    targets.map(Smoothed::at)
}

/// The patches, their versions (so a voice reconfigures its envelopes only when its patch
/// actually changed; reconfiguring every block would bend a linear decay into a curve), and each
/// patch's smoothed channel gains for its three buses.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PatchTable {
    patches: [Patch; PATCH_COUNT],
    versions: [u32; PATCH_COUNT],
    gains: [BusGains; PATCH_COUNT],
}

impl PatchTable {
    /// Every patch set to `initial`, with gains settled at `initial.bus_gains()`.
    #[expect(
        clippy::large_types_passed_by_value,
        reason = "copied into the table once, when the synth is built"
    )]
    pub(crate) fn new(initial: Patch) -> Self {
        Self {
            patches: [initial; PATCH_COUNT],
            versions: [0; PATCH_COUNT],
            gains: [at_rest(initial.bus_gains()); PATCH_COUNT],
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

    /// Replaces a patch, aims its smoothed channel gains at the new target, and moves its version on.
    #[expect(
        clippy::large_types_passed_by_value,
        reason = "copied into the table once, on a change of a control"
    )]
    pub(crate) fn set(&mut self, id: PatchId, patch: Patch) {
        let index = id.index();
        if let (Some(slot), Some(version), Some(gains)) = (
            self.patches.get_mut(index),
            self.versions.get_mut(index),
            self.gains.get_mut(index),
        ) {
            *slot = patch;
            *version = version.wrapping_add(1);
            for (bus, target) in gains.iter_mut().zip(patch.bus_gains()) {
                bus.aim(target);
            }
        }
    }

    /// Snaps every patch's smoothed gains to its current target (used on stop/clear).
    pub(crate) fn settle_gains(&mut self) {
        for gains in &mut self.gains {
            for bus in gains {
                bus.settle();
            }
        }
    }

    /// Advances every patch's smoothed gains by `fraction` and returns `(start, end)` ramps, for
    /// each bus of each patch.
    pub(crate) fn advance_gains(&mut self, fraction: f32) -> [BusRamps; PATCH_COUNT] {
        let mut ramps = [[([0.0_f32; 2], [0.0_f32; 2]); 3]; PATCH_COUNT];
        for (patch_ramps, gains) in ramps.iter_mut().zip(self.gains.iter_mut()) {
            for (ramp, bus) in patch_ramps.iter_mut().zip(gains.iter_mut()) {
                *ramp = bus.advance(fraction);
            }
        }
        ramps
    }
}

/// The channel gains a patch is playing at, moving toward its target without a jump.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Smoothed {
    current: [f32; 2],
    target: [f32; 2],
}

impl Smoothed {
    /// At rest on `gains`.
    const fn at(gains: [f32; 2]) -> Self {
        Self {
            current: gains,
            target: gains,
        }
    }

    /// Aims at new gains; the current ones move there over the next blocks.
    const fn aim(&mut self, gains: [f32; 2]) {
        self.target = gains;
    }

    /// Jumps to the target (the stop button: nothing sounds, so nothing can click).
    const fn settle(&mut self) {
        self.current = self.target;
    }

    /// The gains at the start and end of a block of `fraction` of the smoothing time (clamped to
    /// 1), and moves to the end. A block's gains are ramped linearly between the two.
    fn advance(&mut self, fraction: f32) -> ([f32; 2], [f32; 2]) {
        let step = fraction.clamp(0.0, 1.0);
        let start = self.current;
        let [left, right] = self.current;
        let [aim_left, aim_right] = self.target;
        self.current = [left + (aim_left - left) * step, right + (aim_right - right) * step];
        (start, self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pan_law_keeps_power_constant_and_centre_is_equal() {
        bandtable_proptest::check_all!(
            "synth_pan_constant_power",
            |source| f32::from(i16::try_from(source.i32_in(-1000, 1000)).unwrap_or(0)) / 1000.0,
            |pan| {
                let [left, right] = pan_gains(*pan);
                (left.mul_add(left, right * right) - 1.0).abs() < 1e-6 && left >= -1e-7 && right >= -1e-7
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
        slow_attack.voice.envelopes[0].adsr.attack_seconds = 9.0;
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
