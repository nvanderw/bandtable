//! The slots of a voice at work: each sample, the sources are read, and what the slots add to every
//! target is summed (`modulation.rs` has the sources, the targets and a slot's setting).
//!
//! **No clicks.** A slot's amount glides to its setting. When its source or target changes while a
//! note sounds, the amount ramps to zero, the routing switches, and it ramps back, so a change of
//! routing never steps. A new note starts at its settings.

use crate::modulation::{EG_COUNT, SLOT_COUNT, SOURCE_COUNT, SlotConfig, Source, Target};

/// The values of the sources at one sample, in the order of [`Source::ALL`].
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sources {
    pub(crate) values: [f32; SOURCE_COUNT],
}

impl Sources {
    fn get(&self, source: Source) -> f32 {
        self.values.get(source.index()).copied().unwrap_or(0.0)
    }
}

/// What the slots add to each target, in the target's own units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Offsets {
    pub(crate) pitch_semitones: f32,
    pub(crate) wavetable: f32,
    pub(crate) pulse_width: f32,
    pub(crate) cutoff_octaves: f32,
    pub(crate) resonance: f32,
    pub(crate) noise: f32,
    pub(crate) level: f32,
    pub(crate) pan: f32,
    pub(crate) fm_index: f32,
}

impl Offsets {
    fn add(&mut self, target: Target, amount: f32) {
        let slot = match target {
            Target::Pitch => &mut self.pitch_semitones,
            Target::Wavetable => &mut self.wavetable,
            Target::PulseWidth => &mut self.pulse_width,
            Target::Cutoff => &mut self.cutoff_octaves,
            Target::Resonance => &mut self.resonance,
            Target::Noise => &mut self.noise,
            Target::Level => &mut self.level,
            Target::Pan => &mut self.pan,
            Target::FmIndex => &mut self.fm_index,
        };
        *slot += amount;
    }
}

/// One slot as the voice plays it now: gliding toward its setting.
#[derive(Clone, Copy, Debug)]
struct SlotState {
    source: Source,
    target: Target,
    amount: f32,
}

/// The slots of a voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Router {
    slots: [SlotState; SLOT_COUNT],
}

/// Below this, an amount that is ramping out counts as zero and the routing may switch.
const SWITCH_BELOW: f32 = 1.0e-3;

/// Below this, an amount whose setting is zero is zero: far below what any target can hear.
const SNAP_BELOW: f32 = 1.0e-6;

impl Router {
    pub(crate) const fn new() -> Self {
        Self {
            slots: [SlotState {
                source: Source::None,
                target: Target::Pitch,
                amount: 0.0,
            }; SLOT_COUNT],
        }
    }

    /// A new note starts at its settings; only later changes glide.
    pub(crate) fn start(&mut self, config: &[SlotConfig; SLOT_COUNT]) {
        for (state, slot) in self.slots.iter_mut().zip(config) {
            *state = SlotState {
                source: slot.source,
                target: slot.target,
                amount: slot.amount,
            };
        }
    }

    /// The most the slots can raise the pitch, in semitones, as they are and as they are set:
    /// what the table for the note must allow for.
    pub(crate) fn pitch_reach(&self, config: &[SlotConfig; SLOT_COUNT]) -> f32 {
        self.slots
            .iter()
            .zip(config)
            .filter(|(state, slot)| {
                (state.source != Source::None && state.target == Target::Pitch)
                    || (slot.source != Source::None && slot.target == Target::Pitch)
            })
            .map(|(state, slot)| state.amount.abs().max(slot.amount.abs()) * Target::Pitch.full_scale())
            .fold(0.0, |total, reach| total + reach)
    }

    /// Which envelopes feed `target`, as the slots are and as they are set: an envelope counts
    /// when a slot routes it there with an amount that is not zero.
    pub(crate) fn envelopes_to(&self, config: &[SlotConfig; SLOT_COUNT], target: Target) -> [bool; EG_COUNT] {
        let mut feeds = [false; EG_COUNT];
        let routed = self
            .slots
            .iter()
            .map(|state| (state.source, state.target, state.amount))
            .chain(config.iter().map(|slot| (slot.source, slot.target, slot.amount)));
        for (source, aimed, amount) in routed {
            let envelope = source.envelope().and_then(|position| feeds.get_mut(position));
            if let Some(feed) = envelope.filter(|_| aimed == target && amount.abs() > 0.0) {
                *feed = true;
            }
        }
        feeds
    }

    /// Moves every slot one sample and returns what they add. `rate` is the share of the distance
    /// to its setting an amount covers each sample.
    pub(crate) fn step(&mut self, config: &[SlotConfig; SLOT_COUNT], rate: f32, sources: &Sources) -> Offsets {
        let mut offsets = Offsets::default();
        // Nothing routed, nothing fading out: the common case costs these few comparisons.
        let silent = |source: Source| source == Source::None;
        if self.slots.iter().all(|state| silent(state.source)) && config.iter().all(|slot| silent(slot.source)) {
            return offsets;
        }
        for (state, slot) in self.slots.iter_mut().zip(config) {
            let changing = state.source != slot.source || state.target != slot.target;
            if changing && state.source == Source::None {
                // Nothing was sounding in it: the new routing fades in from zero.
                *state = SlotState {
                    source: slot.source,
                    target: slot.target,
                    amount: 0.0,
                };
            }
            let aim = if state.source != slot.source || state.target != slot.target {
                0.0
            } else {
                slot.amount
            };
            state.amount += (aim - state.amount) * rate;
            // A slot set to zero ends exactly at zero (no subnormal numbers, and the fast path applies).
            if aim.abs() < f32::MIN_POSITIVE && state.amount.abs() < SNAP_BELOW {
                state.amount = 0.0;
            }
            if changing && state.amount.abs() < SWITCH_BELOW {
                state.source = slot.source;
                state.target = slot.target;
                state.amount = 0.0;
            }
            if state.source == Source::None || state.amount.abs() < f32::MIN_POSITIVE {
                continue;
            }
            offsets.add(
                state.target,
                sources.get(state.source) * state.amount * state.target.full_scale(),
            );
        }
        offsets
    }
}
