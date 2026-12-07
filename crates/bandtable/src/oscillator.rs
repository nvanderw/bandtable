//! A phase-accumulator oscillator reading band-limited wavetables with linear interpolation, and
//! morphing between the shapes (like the TS `getBlendedSample`).

use crate::cast::{floor_index, index_to_f64, narrow};
use crate::wavetable::{Fade, Shape, TABLE_SIZE, WaveFamily, Wavetables};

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
        let sample = morphed_sample(tables, table_index, Wave::classic(morph, SQUARE_WIDTH), self.phase);
        self.advance();
        sample
    }

    /// The current sample, without advancing: the shapes at `morph` with the square played as a
    /// pulse of `width`, from table `table_index`. While a kernel switch crossfades, the older
    /// set is read too: the sample is the older set's, moved toward the current set's by the
    /// fade's weight (plans/archive/player.md, P.13). Only the weight moves, so the difference between the
    /// sets is spread over the fade; the caller advances the fade once per sample.
    pub(crate) fn sample(&self, tables: &Wavetables, fade: Option<&Fade<'_>>, table_index: usize, wave: Wave) -> f32 {
        let current = morphed_sample(tables, table_index, wave, self.phase);
        let Some(fade) = fade else {
            return current;
        };
        let older = morphed_sample(fade.from, table_index, wave, self.phase);
        older + (current - older) * fade.weight
    }

    /// Starts the cycle at `phase`, in cycles within `[0, 1)`.
    pub(crate) const fn start_at(&mut self, phase: f64) {
        self.phase = phase;
    }

    /// Moves the phase on by one sample.
    pub(crate) fn advance(&mut self) {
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

/// The pulse width that is the square itself.
pub(crate) const SQUARE_WIDTH: f32 = 0.5;

/// A pulse of `width` (the share of the cycle spent high), from two reads of the band-limited saw.
///
/// A pulse is a saw minus a copy of itself shifted by the width, so it holds no harmonic the saw
/// does not and obeys both Nyquist limits at every width. The saw's downward jump becomes the
/// pulse's falling edge, and its shifted copy, subtracted, the rising edge; the two ramps cancel.
/// There is no DC. The result is scaled so that the two levels never exceed the square's, and at
/// `0.5` it is the square table's own sample up to rounding: the square's harmonics are the odd
/// ones of the saw, doubled, so one constant, read off the tables at a quarter cycle (where both
/// are an exact sum of the same terms), turns one into the other for any kernel.
fn pulse_sample(tables: &Wavetables, table_index: usize, width: f32, phase: f64) -> f32 {
    let saw = tables.table(Shape::Saw, table_index);
    let square = tables.table(Shape::Square, table_index);
    let quarter = TABLE_SIZE >> 2;
    let saw_quarter = saw.get(quarter).copied().unwrap_or(0.0);
    let square_quarter = square.get(quarter).copied().unwrap_or(0.0);
    let shifted = {
        let moved = phase + f64::from(width);
        if moved >= 1.0 { moved - 1.0 } else { moved }
    };
    let difference = lookup(saw, phase) - lookup(saw, shifted);
    // `2 * saw(1/4)` is the difference at a width of one half; its ratio to the square's sample
    // there is the same at every phase.
    let to_square = if saw_quarter.abs() < 1.0e-9 {
        0.0
    } else {
        square_quarter / (2.0 * saw_quarter)
    };
    to_square * difference / (2.0 * width.max(1.0 - width))
}

/// What an oscillator reads: where in which family of wave frames, and the pulse's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Wave {
    /// The wavetable position, 0 to [`MAX_MORPH`], spread over the family's frames.
    pub(crate) morph: f32,
    /// The pulse width, for the classic square (a width of one half is the square itself).
    pub(crate) width: f32,
    pub(crate) family: WaveFamily,
}

impl Wave {
    /// Position `morph` of `family`, the classic square a pulse of `width`.
    pub(crate) const fn new(family: WaveFamily, morph: f32, width: f32) -> Self {
        Self { morph, width, family }
    }

    /// The classic shapes at `morph`, the square a pulse of `width`.
    pub(crate) const fn classic(morph: f32, width: f32) -> Self {
        Self::new(WaveFamily::Classic, morph, width)
    }
}

/// The blend of two neighboring frames of a family built on demand: `morph` from 0 to 3 is spread
/// over its frames. `None` if the family is not built yet.
fn family_sample(tables: &Wavetables, table_index: usize, wave: Wave, phase: f64) -> Option<f32> {
    // The classic shapes have their own read, with the pulse.
    if wave.family.extra_index().is_none() || !tables.is_built(wave.family) {
        return None;
    }
    let last = wave.family.frames().saturating_sub(1);
    let position = wave.morph.clamp(0.0, MAX_MORPH) / MAX_MORPH * narrow(index_to_f64(last));
    let lower = floor_index(f64::from(position)).min(last.saturating_sub(1));
    let weight = position - narrow(index_to_f64(lower));
    let at = |frame: usize| lookup(tables.frame_table(wave.family, frame, table_index), phase);
    let first = at(lower);
    Some(first + (at(lower.saturating_add(1)) - first) * weight)
}

/// The blend of two neighboring shapes at `morph` (position 1.5 is half triangle, half square),
/// with the square played as a pulse of `width` (a width of one half is the square itself). A
/// wave of another family is its frames' blend, or, while that family is not built yet, the
/// classic shapes at the same position.
pub(crate) fn morphed_sample(tables: &Wavetables, table_index: usize, wave: Wave, phase: f64) -> f32 {
    if let Some(sample) = family_sample(tables, table_index, wave, phase) {
        return sample;
    }
    let Wave { morph, width, .. } = wave;
    let position = morph.clamp(0.0, MAX_MORPH);
    let lower = floor_index(f64::from(position)).min(2);
    let weight = position - narrow(index_to_f64(lower));
    let shape_at = |offset: usize| Shape::ALL.get(lower.saturating_add(offset)).copied().unwrap_or(Shape::Saw);
    let read = |shape: Shape| {
        if shape == Shape::Square && (width - SQUARE_WIDTH).abs() > PULSE_EPSILON {
            pulse_sample(tables, table_index, width, phase)
        } else {
            lookup(tables.table(shape, table_index), phase)
        }
    };
    let first = read(shape_at(0));
    let second = read(shape_at(1));
    first + (second - first) * weight
}

/// A width this close to one half is the square: the pulse and the square differ by less than rounding.
const PULSE_EPSILON: f32 = 1.0e-6;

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
            let expected = libm::sin(2.0 * core::f64::consts::PI * 1000.0 * f64::from(step) / 48_000.0);
            let got = oscillator.next_sample(&tables, index, 0.0);
            assert!((f64::from(got) - expected).abs() < 1e-4, "step {step}: {got} vs {expected}");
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
    fn morphing_blends_neighboring_shapes() {
        let tables = Wavetables::default();
        let index = 10;
        let phase = 0.1;
        let at = |morph: f32| morphed_sample(&tables, index, Wave::classic(morph, SQUARE_WIDTH), phase);
        let triangle = lookup(tables.table(Shape::Triangle, index), phase);
        let square = lookup(tables.table(Shape::Square, index), phase);
        assert!((at(1.0) - triangle).abs() < 1e-6);
        assert!((at(2.0) - square).abs() < 1e-6);
        assert!((at(1.5) - triangle.midpoint(square)).abs() < 1e-6);
        // Out-of-range positions clamp to the ends.
        assert!((at(-4.0) - at(0.0)).abs() < 1e-9);
        assert!((at(9.0) - at(3.0)).abs() < 1e-9);
    }

    /// A phase from a number of thousandths of a cycle.
    fn phase_of(thousandths: usize) -> f64 {
        f64::from(u16::try_from(thousandths).unwrap_or(0)) / 1000.0
    }

    #[test]
    fn the_pulse_at_one_half_is_the_square_table() {
        let tables = Wavetables::default();
        mt_proptest::check!(
            "oscillator_pulse_half_is_square",
            |source| (source.usize_in(0, 27), source.usize_in(0, 999)),
            |&(index, thousandths)| {
                let phase = phase_of(thousandths);
                let pulse = pulse_sample(&tables, index, SQUARE_WIDTH, phase);
                let square = lookup(tables.table(Shape::Square, index), phase);
                (pulse - square).abs() < 1e-6
            }
        );
    }

    #[test]
    fn a_pulse_has_no_dc_and_never_exceeds_the_squares_level() {
        let tables = Wavetables::default();
        mt_proptest::check!(
            "oscillator_pulse_no_dc_and_bounded",
            // From tables with about 16 harmonics: with fewer, the ripple of a narrow pulse is a
            // larger share of its height than the square's, which has half as many edges.
            |source| (source.usize_in(12, 27), source.usize_in(50, 950)),
            |&(index, width_thousandths)| {
                let width = f32::from(u16::try_from(width_thousandths).unwrap_or(500)) / 1000.0;
                let square_peak = tables
                    .table(Shape::Square, index)
                    .iter()
                    .fold(0.0_f32, |peak, v| peak.max(v.abs()));
                let (mut sum, mut peak) = (0.0_f64, 0.0_f32);
                for step in 0..4096_u16 {
                    let sample = pulse_sample(&tables, index, width, f64::from(step) / 4096.0);
                    sum += f64::from(sample);
                    peak = peak.max(sample.abs());
                }
                (sum / 4096.0).abs() < 2e-3 && peak <= square_peak * 1.1
            }
        );
    }

    #[test]
    fn modulating_the_width_through_one_half_does_not_step() {
        let tables = Wavetables::default();
        let at = |width: f32| morphed_sample(&tables, 12, Wave::classic(2.0, width), 0.3);
        assert!((at(0.5 - 2.0e-6) - at(0.5)).abs() < 1e-4);
        assert!((at(0.5 + 2.0e-6) - at(0.5)).abs() < 1e-4);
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
