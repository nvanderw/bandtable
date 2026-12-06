//! Analog drift: a slow, seeded, bounded wander of each unison copy's pitch and of the filter's
//! cutoff, as an analog oscillator's and filter's components wander with temperature.
//!
//! Each of the (up to seven) copies and the cutoff has its own channel: white noise from the note's
//! own generator through a one-pole low-pass of about 0.5 Hz, rescaled so the typical excursion
//! reaches the bound and clamped to it, so the bound always holds. The generator is seeded from the
//! synth's seed and the note's key (as the noise is, never from the pool voice a note lands in), with
//! a salt of its own, so drift never moves the noise or the LFOs' random draws. At an amount of 0
//! nothing runs.

use libm::{expf, sqrtf};

use crate::noise::Noise;
use crate::unison::MAX_COPIES;

/// The most a copy's pitch wanders at an amount of 1, in cents.
pub(crate) const MAX_PITCH_CENTS: f32 = 6.0;

/// The most the cutoff wanders at an amount of 1, in octaves (a sixth of one).
pub(crate) const MAX_CUTOFF_OCTAVES: f32 = 1.0 / 6.0;

/// The corner frequency of the wander's low-pass, in hertz.
const CORNER_HZ: f32 = 0.5;

/// The wander is moved every this many samples (a power of two), as the pitch is applied.
const PERIOD: u8 = 4;

/// Keeps the drift's generator apart from the note's own noise and LFO draws.
const SALT: u32 = 0xD21F_7A5B;

/// A channel per copy, and one for the cutoff.
const CHANNELS: usize = MAX_COPIES + 1;

/// The drift of one voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Drift {
    noise: Noise,
    /// The low-passed noise of each channel, in the range of the noise (−1 to 1).
    state: [f32; CHANNELS],
    /// Each copy's pitch wander now, in cents.
    cents: [f32; MAX_COPIES],
    /// The cutoff's wander now, in octaves.
    cutoff: f32,
    /// The amount in use: it glides to the setting.
    amount: f32,
    tick: u8,
    /// How far the low-pass moves toward the noise at each step.
    coefficient: f32,
    /// What the low-passed noise is multiplied by: three of its standard deviations reach the bound.
    scale: f32,
}

impl Drift {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let coefficient = 1.0 - expf(-core::f32::consts::TAU * CORNER_HZ * f32::from(PERIOD) / sample_rate);
        // The low-passed noise of unit variance 1/3 (uniform in −1 to 1) has the variance
        // coefficient / (2 − coefficient) / 3.
        let deviation = sqrtf(coefficient / (2.0 - coefficient) / 3.0);
        Self {
            noise: Noise::unseeded(),
            state: [0.0; CHANNELS],
            cents: [0.0; MAX_COPIES],
            cutoff: 0.0,
            amount: 0.0,
            tick: 0,
            coefficient,
            scale: 1.0 / (3.0 * deviation),
        }
    }

    /// Starts a note: a generator from the synth's seed and the note's key, no wander yet, and the
    /// setting's amount at once.
    pub(crate) const fn start(&mut self, (seed, key): (u32, u32), amount: f32) {
        self.noise = Noise::new(seed ^ SALT, key);
        self.state = [0.0; CHANNELS];
        self.cents = [0.0; MAX_COPIES];
        self.cutoff = 0.0;
        self.amount = amount;
        self.tick = 0;
    }

    /// Moves one sample. `target` is the amount set, and `rate` how far the amount glides toward
    /// it each sample.
    pub(crate) fn step(&mut self, target: f32, rate: f32) {
        if target <= 0.0 && self.amount == 0.0 {
            return;
        }
        self.amount += (target - self.amount) * rate;
        if target <= 0.0 && self.amount < 1.0e-6 {
            self.amount = 0.0;
        }
        self.tick = self.tick.wrapping_add(1) & (PERIOD - 1);
        if self.tick != 0 {
            return;
        }
        if self.amount <= 0.0 {
            self.cents = [0.0; MAX_COPIES];
            self.cutoff = 0.0;
            return;
        }
        for channel in &mut self.state {
            *channel += (self.noise.next() - *channel) * self.coefficient;
        }
        let bounded = |level: f32| (level * self.scale).clamp(-1.0, 1.0) * self.amount;
        for (cents, level) in self.cents.iter_mut().zip(&self.state) {
            *cents = bounded(*level) * MAX_PITCH_CENTS;
        }
        self.cutoff = self.state.last().map_or(0.0, |level| bounded(*level)) * MAX_CUTOFF_OCTAVES;
    }

    /// Each copy's pitch wander now, in cents.
    pub(crate) const fn cents(&self) -> [f32; MAX_COPIES] {
        self.cents
    }

    /// The cutoff's wander now, in octaves.
    pub(crate) const fn cutoff(&self) -> f32 {
        self.cutoff
    }

    /// The most a copy's pitch can be raised by the wander, in semitones, with the amount set or
    /// still gliding: what the table for the note must allow for.
    pub(crate) fn reach(&self, target: f32) -> f32 {
        self.amount.max(target).clamp(0.0, 1.0) * MAX_PITCH_CENTS / 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// A drift started with `amount`, stepped `steps` samples, with what each step gave.
    fn run(key: u32, amount: f32, steps: usize) -> alloc::vec::Vec<([f32; MAX_COPIES], f32)> {
        let mut drift = Drift::new(RATE);
        drift.start((7, key), amount);
        (0..steps)
            .map(|_| {
                drift.step(amount, 0.01);
                (drift.cents(), drift.cutoff())
            })
            .collect()
    }

    #[test]
    fn an_amount_of_zero_is_no_wander_at_all() {
        assert!(
            run(1, 0.0, 96_000)
                .iter()
                .all(|(cents, cutoff)| cents.iter().all(|cent| *cent == 0.0) && *cutoff == 0.0)
        );
    }

    #[test]
    fn the_wander_stays_inside_its_bound_for_any_seed_and_reaches_most_of_it() {
        let mut widest = 0.0_f32;
        for key in 0..8 {
            for (cents, cutoff) in run(key, 1.0, 1_920_000) {
                assert!(cents.iter().all(|cent| cent.abs() <= MAX_PITCH_CENTS + 1e-4), "{cents:?}");
                assert!(cutoff.abs() <= MAX_CUTOFF_OCTAVES + 1e-6, "{cutoff}");
                widest = widest.max(cents.iter().fold(0.0_f32, |most, cent| most.max(cent.abs())));
            }
        }
        assert!(widest > 0.5 * MAX_PITCH_CENTS, "{widest}");
    }

    #[test]
    fn the_same_seed_and_key_wander_alike_and_other_keys_and_copies_do_not() {
        let first = run(3, 1.0, 240_000);
        assert_eq!(first, run(3, 1.0, 240_000));
        assert_ne!(first, run(4, 1.0, 240_000));
        let moved = |channel: usize| {
            first
                .iter()
                .map(|(cents, _)| cents[channel])
                .collect::<alloc::vec::Vec<f32>>()
        };
        assert_ne!(moved(0), moved(1), "copies wander independently");
    }

    #[test]
    fn the_wander_is_slow() {
        // Each step moves the low-passed noise by at most twice the filter's coefficient (about
        // 0.16 cents here), so no step is a jump anyone could hear.
        let steps = run(5, 1.0, 240_000);
        let largest = steps
            .windows(2)
            .map(|pair| (pair[1].0[0] - pair[0].0[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(largest < 0.03 * MAX_PITCH_CENTS, "{largest}");
    }
}
