//! A phase-accumulator oscillator reading band-limited wavetables with linear interpolation, and
//! morphing between the shapes (like the TS `getBlendedSample`).

use crate::cast::{floor_index, index_to_f64, narrow};
use crate::wavetable::{Fade, Shape, TABLE_SIZE, Wavetables};

/// The highest morph position: 0 is a sine, 1 a triangle, 2 a square, 3 a saw.
pub(crate) const MAX_MORPH: f32 = 3.0;

/// A phase accumulator. The phase is an `f64` in `[0, 1)`, so a long note does not drift.
#[derive(Clone, Copy, Debug, Default)]
pub struct Oscillator {
    phase: f64,
    increment: f64,
}

impl Oscillator {
    /// An oscillator at phase zero, silent until [`Oscillator::set_frequency`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: 0.0,
            increment: 0.0,
        }
    }

    /// Sets the pitch: the phase advances by `frequency / sample_rate` cycles per sample.
    pub fn set_frequency(&mut self, frequency_hz: f32, sample_rate: f32) {
        self.increment = f64::from(frequency_hz) / f64::from(sample_rate);
    }

    /// Restarts the cycle.
    pub const fn reset(&mut self) {
        self.phase = 0.0;
    }

    /// The current phase in cycles, `[0, 1)`.
    #[must_use]
    pub const fn phase(&self) -> f64 {
        self.phase
    }

    /// Returns the current sample (the shapes at `morph`, from table `table_index`) and advances.
    pub fn next_sample(&mut self, tables: &Wavetables, table_index: usize, morph: f32) -> f32 {
        let sample = morphed_sample(tables, table_index, morph, self.phase);
        self.advance();
        sample
    }

    /// Like [`Oscillator::next_sample`], reading the older set of a crossfade too: the sample is
    /// the older set's, moved toward the current set's by the fade's weight (plans/player.md,
    /// P.13). Only the weight moves, so the difference between the sets is spread over the fade.
    pub(crate) fn next_sample_fading(
        &mut self,
        tables: &Wavetables,
        fade: &mut Fade<'_>,
        (table_index, morph): (usize, f32),
    ) -> f32 {
        let current = morphed_sample(tables, table_index, morph, self.phase);
        let older = morphed_sample(fade.from, table_index, morph, self.phase);
        let sample = older + (current - older) * fade.weight;
        fade.advance();
        self.advance();
        sample
    }

    /// Moves the phase on by one sample.
    fn advance(&mut self) {
        self.phase += self.increment;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            if self.phase >= 1.0 {
                self.phase = 0.0;
            }
        }
    }
}

/// One table at a phase in `[0, 1)`, linearly interpolated.
pub(crate) fn lookup(table: &[f32], phase: f64) -> f32 {
    let position = phase * index_to_f64(TABLE_SIZE);
    let index = floor_index(position);
    let fraction = narrow(position - index_to_f64(index));
    let low = table.get(index).copied().unwrap_or(0.0);
    let high = table.get(index.saturating_add(1)).copied().unwrap_or(low);
    low + (high - low) * fraction
}

/// The blend of two neighbouring shapes at `morph`: position 1.5 is half triangle, half square.
pub(crate) fn morphed_sample(
    tables: &Wavetables,
    table_index: usize,
    morph: f32,
    phase: f64,
) -> f32 {
    let position = morph.clamp(0.0, MAX_MORPH);
    let lower = floor_index(f64::from(position)).min(2);
    let weight = position - narrow(index_to_f64(lower));
    let shape_at = |offset: usize| {
        Shape::ALL
            .get(lower.saturating_add(offset))
            .copied()
            .unwrap_or(Shape::Saw)
    };
    let first = lookup(tables.table(shape_at(0), table_index), phase);
    let second = lookup(tables.table(shape_at(1), table_index), phase);
    first + (second - first) * weight
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_oscillator_follows_the_sine() {
        let tables = Wavetables::default();
        let mut oscillator = Oscillator::new();
        oscillator.set_frequency(1000.0, 48_000.0);
        let index = tables.table_index_for(1000.0, 48_000.0).unwrap();
        for step in 0..200_u32 {
            let expected =
                libm::sin(2.0 * core::f64::consts::PI * 1000.0 * f64::from(step) / 48_000.0);
            let got = oscillator.next_sample(&tables, index, 0.0);
            assert!(
                (f64::from(got) - expected).abs() < 1e-4,
                "step {step}: {got} vs {expected}"
            );
        }
    }

    #[test]
    fn the_phase_wraps_and_stays_in_range() {
        let tables = Wavetables::default();
        let mut oscillator = Oscillator::new();
        oscillator.set_frequency(440.0, 48_000.0);
        for _ in 0..100_000 {
            oscillator.next_sample(&tables, 10, 1.5);
            assert!((0.0..1.0).contains(&oscillator.phase()));
        }
    }

    #[test]
    fn morphing_blends_neighbouring_shapes() {
        let tables = Wavetables::default();
        let index = 10;
        let phase = 0.1;
        let at = |morph: f32| morphed_sample(&tables, index, morph, phase);
        let triangle = lookup(tables.table(Shape::Triangle, index), phase);
        let square = lookup(tables.table(Shape::Square, index), phase);
        assert!((at(1.0) - triangle).abs() < 1e-6);
        assert!((at(2.0) - square).abs() < 1e-6);
        assert!((at(1.5) - triangle.midpoint(square)).abs() < 1e-6);
        // Out-of-range positions clamp to the ends.
        assert!((at(-4.0) - at(0.0)).abs() < 1e-9);
        assert!((at(9.0) - at(3.0)).abs() < 1e-9);
    }

    #[test]
    fn lookup_interpolates_between_entries() {
        let table = [0.0_f32, 1.0, 0.0];
        // A table of 4096 entries maps phase 1/4096 to index 1; here the table is short, so the
        // missing guard entries read as the previous value.
        assert!((lookup(&table, 0.5 / 4096.0) - 0.5).abs() < 1e-6);
        assert_eq!(lookup(&[], 0.3), 0.0);
    }
}
