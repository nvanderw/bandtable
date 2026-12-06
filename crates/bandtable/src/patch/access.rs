//! Reading and writing a patch's settings by their numbers in the table (`params.rs`).

use super::params::param;
use super::table::PATCH_PARAMS;
use super::{InvalidPatch, Patch};
use crate::envelope::Curve;
use crate::filter::FilterMode;
use crate::lfo::LfoShape;
use crate::modulation::{EG_COUNT, LFO_COUNT, SLOT_COUNT, Source, Target};
use crate::mono::VoiceMode;
use crate::unison::UnisonConfig;
use crate::wavetable::WaveFamily;

/// Upper bound on voice-steal crossfade duration in seconds.
const MAX_STEAL_FADE_SECONDS: f32 = 1.0;

/// The number of an envelope's first setting; each has six: on, attack, decay, sustain, release, curve.
const FIRST_EG_ID: u32 = 14;
const EG_SETTINGS: u32 = 6;

/// The number of an LFO's first setting; each has four: on, rate, shape, fade.
const FIRST_LFO_ID: u32 = 38;
const LFO_SETTINGS: u32 = 4;

/// The number of the first modulation setting; each slot has three: source, amount, target.
const FIRST_SLOT_ID: u32 = 54;
const SLOT_SETTINGS: u32 = 3;

/// Which of `count` blocks of `size` settings starting at `first` the setting `id` is in, and
/// which of the block's settings it is.
fn block(id: u32, (first, size, count): (u32, u32, usize)) -> Option<(usize, u32)> {
    let relative = id.checked_sub(first)?;
    let index = usize::try_from(relative.checked_div(size)?)
        .ok()
        .filter(|index| *index < count)?;
    Some((index, relative.rem_euclid(size)))
}

fn envelope_setting(id: u32) -> Option<(usize, u32)> {
    block(id, (FIRST_EG_ID, EG_SETTINGS, EG_COUNT))
}

fn lfo_setting(id: u32) -> Option<(usize, u32)> {
    block(id, (FIRST_LFO_ID, LFO_SETTINGS, LFO_COUNT))
}

/// Which slot and which of its three settings (0 source, 1 amount, 2 target) the setting `id` is.
fn slot_setting(id: u32) -> Option<(usize, u32)> {
    block(id, (FIRST_SLOT_ID, SLOT_SETTINGS, SLOT_COUNT))
}

/// A switch as a table value.
const fn flag(on: bool) -> f32 {
    if on { 1.0 } else { 0.0 }
}

impl Patch {
    /// The setting `id` when it is a plain number.
    fn number_mut(&mut self, id: u32) -> Option<&mut f32> {
        let voice = &mut self.voice;
        if let Some((slot, 1)) = slot_setting(id) {
            return voice.slots.get_mut(slot).map(|slot| &mut slot.amount);
        }
        if let Some((position, kind)) = envelope_setting(id) {
            let adsr = &mut voice.envelopes.get_mut(position)?.adsr;
            return Some(match kind {
                1 => &mut adsr.attack_seconds,
                2 => &mut adsr.decay_seconds,
                3 => &mut adsr.sustain,
                4 => &mut adsr.release_seconds,
                _ => return None,
            });
        }
        if let Some((position, kind)) = lfo_setting(id) {
            let lfo = &mut voice.lfos.get_mut(position)?.lfo;
            return Some(match kind {
                1 => &mut lfo.rate_hz,
                3 => &mut lfo.fade_seconds,
                _ => return None,
            });
        }
        Some(match id {
            0 => &mut self.gain,
            1 => &mut self.pan,
            2 => &mut voice.morph,
            3 => &mut voice.pulse_width,
            4 => &mut voice.noise,
            5 => &mut voice.level,
            7 => &mut voice.filter.cutoff_hz,
            8 => &mut voice.filter.resonance,
            9 => &mut voice.filter.key_track,
            10 => &mut voice.filter.velocity_octaves,
            12 => &mut voice.unison.detune_cents,
            13 => &mut voice.unison.spread,
            102 => &mut self.chorus_send,
            103 => &mut self.delay_send,
            104 => &mut voice.fm.level,
            105 => &mut voice.fm.ratio,
            106 => &mut voice.fm.index,
            108 => &mut voice.glide_seconds,
            109 => &mut voice.drift,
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
        if let Some((position, kind)) = envelope_setting(id) {
            let envelope = voice.envelopes.get(position)?;
            return match kind {
                0 => Some(flag(envelope.on)),
                5 => Some(envelope.adsr.curve.value()),
                _ => None,
            };
        }
        if let Some((position, kind)) = lfo_setting(id) {
            let lfo = voice.lfos.get(position)?;
            return match kind {
                0 => Some(flag(lfo.on)),
                2 => Some(lfo.lfo.shape.value()),
                _ => None,
            };
        }
        match id {
            6 => Some(voice.filter.mode.value()),
            11 => Some(f32::from(voice.unison.copies)),
            107 => Some(voice.mode.value()),
            110 => Some(voice.family.value()),
            _ => None,
        }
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
        if let Some((position, kind)) = envelope_setting(id) {
            let Some(envelope) = voice.envelopes.get_mut(position) else {
                return false;
            };
            match kind {
                0 => envelope.on = value > 0.5,
                5 => envelope.adsr.curve = Curve::from_value(value),
                _ => return false,
            }
            return true;
        }
        if let Some((position, kind)) = lfo_setting(id) {
            let Some(lfo) = voice.lfos.get_mut(position) else {
                return false;
            };
            match kind {
                0 => lfo.on = value > 0.5,
                2 => lfo.lfo.shape = LfoShape::from_value(value),
                _ => return false,
            }
            return true;
        }
        match id {
            6 => voice.filter.mode = FilterMode::from_value(value),
            11 => voice.unison.copies = UnisonConfig::copies_from_value(value),
            107 => voice.mode = VoiceMode::from_value(value),
            110 => voice.family = WaveFamily::from_value(value),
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
