//! Reading and writing a patch's settings by their numbers in the table (`params.rs`).

use super::params::param;
use super::table::PATCH_PARAMS;
use super::{InvalidPatch, Patch};
use crate::envelope::Curve;
use crate::filter::FilterMode;
use crate::lfo::LfoShape;
use crate::modulation::{SLOT_COUNT, Source, Target};
use crate::unison::UnisonConfig;

/// Upper bound on voice-steal crossfade duration in seconds.
const MAX_STEAL_FADE_SECONDS: f32 = 1.0;

/// The number of the first modulation setting; each slot has three: source, amount, target.
const FIRST_SLOT_ID: u32 = 36;

/// Which slot and which of its three settings (0 source, 1 amount, 2 target) the setting `id` is.
fn slot_setting(id: u32) -> Option<(usize, u32)> {
    let relative = id.checked_sub(FIRST_SLOT_ID)?;
    let slot = usize::try_from(relative.checked_div(3)?)
        .ok()
        .filter(|slot| *slot < SLOT_COUNT)?;
    Some((slot, relative.rem_euclid(3)))
}

impl Patch {
    /// The setting `id` when it is a plain number.
    fn number_mut(&mut self, id: u32) -> Option<&mut f32> {
        if let Some((slot, 1)) = slot_setting(id) {
            return self.voice.slots.get_mut(slot).map(|slot| &mut slot.amount);
        }
        let voice = &mut self.voice;
        Some(match id {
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
            17 => &mut voice.filter.cutoff_hz,
            18 => &mut voice.filter.resonance,
            19 => &mut voice.filter.key_track,
            20 => &mut voice.filter.velocity_octaves,
            21 => &mut voice.filter.envelope.attack_seconds,
            22 => &mut voice.filter.envelope.decay_seconds,
            23 => &mut voice.filter.envelope.sustain,
            24 => &mut voice.filter.envelope.release_seconds,
            26 => &mut voice.filter.envelope_octaves,
            27 => &mut voice.pulse_width,
            29 => &mut voice.unison.detune_cents,
            30 => &mut voice.unison.spread,
            31 => &mut voice.noise,
            33 => &mut voice.lfo2.rate_hz,
            35 => &mut voice.lfo2.fade_seconds,
            54 => &mut self.chorus_send,
            55 => &mut self.delay_send,
            _ => return None,
        })
    }

    /// The setting `id` when it is a whole number or a choice: the number, or of the option chosen.
    fn whole(&self, id: u32) -> Option<f32> {
        let voice = &self.voice;
        if let Some((slot, kind)) = slot_setting(id) {
            let slot = voice.slots.get(slot)?;
            return match kind {
                0 => Some(slot.source.value()),
                2 => Some(slot.target.value()),
                _ => None,
            };
        }
        Some(match id {
            14 => voice.amplitude.curve.value(),
            15 => voice.morph_envelope.curve.value(),
            16 => voice.filter.mode.value(),
            25 => voice.filter.envelope.curve.value(),
            28 => f32::from(voice.unison.copies),
            32 => voice.lfo_shape.value(),
            34 => voice.lfo2.shape.value(),
            _ => return None,
        })
    }

    /// Sets the setting `id` if it is a whole number or a choice; `false` if it is not one.
    /// `value` is a whole number in range.
    fn set_whole(&mut self, id: u32, value: f32) -> bool {
        let voice = &mut self.voice;
        if let Some((slot, kind)) = slot_setting(id) {
            let Some(slot) = voice.slots.get_mut(slot) else {
                return false;
            };
            match kind {
                0 => slot.source = Source::from_value(value),
                2 => slot.target = Target::from_value(value),
                _ => return false,
            }
            return true;
        }
        match id {
            14 => voice.amplitude.curve = Curve::from_value(value),
            15 => voice.morph_envelope.curve = Curve::from_value(value),
            16 => voice.filter.mode = FilterMode::from_value(value),
            25 => voice.filter.envelope.curve = Curve::from_value(value),
            28 => voice.unison.copies = UnisonConfig::copies_from_value(value),
            32 => voice.lfo_shape = LfoShape::from_value(value),
            34 => voice.lfo2.shape = LfoShape::from_value(value),
            _ => return false,
        }
        true
    }

    /// The value of setting `id`, or `None` for an unknown number.
    #[must_use]
    pub fn get(&self, id: u32) -> Option<f32> {
        self.whole(id).or_else(|| {
            let mut copy = *self;
            copy.number_mut(id).map(|slot| *slot)
        })
    }

    /// This patch with setting `id` set to `value`.
    ///
    /// # Errors
    ///
    /// [`InvalidPatch`] for an unknown number, or a value that is not finite, is outside the
    /// setting's range, or is not whole for a setting that takes whole numbers.
    pub fn with(mut self, id: u32, value: f32) -> Result<Self, InvalidPatch> {
        let spec = param(id).ok_or(InvalidPatch)?;
        if !spec.accepts(value) {
            return Err(InvalidPatch);
        }
        if !self.set_whole(id, value) {
            *self.number_mut(id).ok_or(InvalidPatch)? = value;
        }
        Ok(self)
    }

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
