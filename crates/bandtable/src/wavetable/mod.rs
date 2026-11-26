//! Band-limited wavetables: the harmonic series of sine, triangle, square and saw.
//!
//! **Two Nyquist limits, both tested** (docs/synth.md).
//!
//! - *Output:* for a note at frequency `f`, the table used holds only harmonics `h` with
//!   `h·f ≤ sr/2`, so nothing above the output Nyquist frequency is generated. A note at or above
//!   `sr/2` is silent.
//! - *Table:* a table of `N` samples can represent at most `N/2` harmonics, and linear
//!   interpolation (a triangle kernel, frequency response sinc²) leaves images of harmonic `h` at
//!   `k·N ± h`, attenuated by about `(h/N)²`. At `h = N/8` there are 8 samples per cycle and the
//!   images are about 36 dB below it. So no table holds a harmonic above `N/8` = 512.
//!
//! There are 28 tables per shape, with highest harmonics spaced in thirds of an octave from 1 to
//! 512 (the plan's design; the TS version kept about 1,200 tables per shape and indexed them by
//! *count* of harmonics, which let odd-harmonic shapes through up to twice Nyquist).

use alloc::vec::Vec;

use crate::cast::{floor_index, index_to_f64, narrow};

/// Samples per cycle in every table (a guard sample is stored after them).
pub const TABLE_SIZE: usize = 4096;
/// Tables per shape.
pub const TABLE_COUNT: usize = 28;
/// The highest harmonic any table holds: `TABLE_SIZE / 8`.
pub const MAX_HARMONIC: u16 = 512;

/// Samples stored per table: one cycle and a guard sample equal to the first, so linear
/// interpolation never wraps.
const STRIDE: usize = TABLE_SIZE + 1;
/// Samples in every table of every shape (four shapes).
const ALL_TABLES_LEN: usize = 4 * TABLE_COUNT * STRIDE;
/// `TABLE_SIZE` is a power of two, so `x & MASK` is `x mod TABLE_SIZE`.
const MASK: usize = TABLE_SIZE - 1;

/// The wave shapes that can be morphed between, in morph order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A sine: one harmonic.
    Sine,
    /// A triangle: odd harmonics falling as 1/h².
    Triangle,
    /// A square: odd harmonics falling as 1/h.
    Square,
    /// A saw: all harmonics falling as 1/h.
    Saw,
}

impl Shape {
    /// Every shape, in morph order.
    pub const ALL: [Self; 4] = [Self::Sine, Self::Triangle, Self::Square, Self::Saw];

    /// The position in morph order: 0 for sine up to 3 for saw.
    #[must_use]
    pub const fn position(self) -> usize {
        match self {
            Self::Sine => 0,
            Self::Triangle => 1,
            Self::Square => 2,
            Self::Saw => 3,
        }
    }

    /// The amplitude of harmonic `harmonic` (1 is the fundamental) before normalization, with
    /// the sign of its sine term: the Fourier series of each shape.
    fn amplitude(self, harmonic: u16) -> f64 {
        let h = f64::from(harmonic);
        let odd = !harmonic.is_multiple_of(2);
        match self {
            Self::Sine => f64::from(u8::from(harmonic == 1)),
            Self::Triangle if odd => {
                // (−1)^((h−1)/2) / h²
                let sign = if (harmonic.saturating_sub(1) >> 1) & 1 == 0 {
                    1.0
                } else {
                    -1.0
                };
                sign / (h * h)
            }
            Self::Square if odd => 1.0 / h,
            Self::Saw => (if odd { 1.0 } else { -1.0 }) / h,
            Self::Triangle | Self::Square => 0.0,
        }
    }
}

/// All wavetables of a synth, built once at startup.
#[derive(Debug)]
pub struct Wavetables {
    /// One sine cycle with a guard sample, shared with the LFO.
    sine: Vec<f32>,
    /// `Shape::ALL.len() × TABLE_COUNT` tables of `STRIDE` samples, flat.
    tables: Vec<f32>,
    highest: [u16; TABLE_COUNT],
}

/// The highest harmonic of each table: `round(2^(k/3))`, so 1, 1, 2, 2, 3, 3, 4, 5, 6, 8 … 512.
fn harmonic_ladder() -> [u16; TABLE_COUNT] {
    let mut ladder = [1_u16; TABLE_COUNT];
    for (step, slot) in ladder.iter_mut().enumerate() {
        let exponent = index_to_f64(step) / 3.0;
        let value = libm::round(libm::pow(2.0, exponent));
        *slot = u16::try_from(floor_index(value))
            .unwrap_or(MAX_HARMONIC)
            .min(MAX_HARMONIC);
    }
    ladder
}

impl Default for Wavetables {
    fn default() -> Self {
        Self::new()
    }
}

impl Wavetables {
    /// Builds every table. This is the expensive step and runs once, in `Synth::new`.
    #[must_use]
    pub fn new() -> Self {
        let sine: Vec<f32> = (0..STRIDE)
            .map(|index| {
                let cycle = index_to_f64(index) / index_to_f64(TABLE_SIZE);
                narrow(libm::sin(2.0 * core::f64::consts::PI * cycle))
            })
            .collect();
        let highest = harmonic_ladder();
        let mut tables = Vec::with_capacity(ALL_TABLES_LEN);
        for shape in Shape::ALL {
            tables.extend(shape_tables(shape, &sine, &highest));
        }
        Self {
            sine,
            tables,
            highest,
        }
    }

    /// The highest harmonic that table `index` holds.
    #[must_use]
    pub fn highest_harmonic(&self, index: usize) -> Option<u16> {
        self.highest.get(index).copied()
    }

    /// The table for a note at `frequency_hz`: the largest with `highest·f ≤ sr/2`. `None` for
    /// a frequency that is not positive, or at or above Nyquist (the note is silent).
    #[must_use]
    pub fn table_index_for(&self, frequency_hz: f32, sample_rate: f32) -> Option<usize> {
        let nyquist = sample_rate / 2.0;
        if frequency_hz.is_nan() || frequency_hz <= 0.0 || frequency_hz >= nyquist {
            return None;
        }
        (0..TABLE_COUNT).rev().find(|index| {
            self.highest
                .get(*index)
                .is_some_and(|h| f32::from(*h) * frequency_hz <= nyquist)
        })
    }

    /// Table `index` of `shape`: `TABLE_SIZE + 1` samples. Empty if `index` is out of range.
    #[must_use]
    pub fn table(&self, shape: Shape, index: usize) -> &[f32] {
        if index >= TABLE_COUNT {
            return &[];
        }
        shape
            .position()
            .saturating_mul(TABLE_COUNT)
            .saturating_add(index)
            .checked_mul(STRIDE)
            .and_then(|from| self.tables.get(from..from.checked_add(STRIDE)?))
            .unwrap_or(&[])
    }

    /// One sine cycle with a guard sample.
    #[must_use]
    pub fn sine(&self) -> &[f32] {
        &self.sine
    }
}

/// The 28 tables of one shape, built by adding harmonics one at a time and snapshotting at each
/// table's highest harmonic, then normalized so that the highest peak of any table is 1.
fn shape_tables(shape: Shape, sine: &[f32], highest: &[u16; TABLE_COUNT]) -> Vec<f32> {
    let mut sum = alloc::vec![0.0_f64; TABLE_SIZE];
    let mut snapshots: Vec<f64> = Vec::with_capacity(TABLE_COUNT * TABLE_SIZE);
    let mut next_table = 0;
    for harmonic in 1..=MAX_HARMONIC {
        let amplitude = shape.amplitude(harmonic);
        if amplitude != 0.0 {
            // sin(2π·h·i/N) is the base sine at index (h·i) mod N.
            let mut at = 0_usize;
            for slot in &mut sum {
                *slot += amplitude * f64::from(sine.get(at).copied().unwrap_or(0.0));
                at = at.wrapping_add(usize::from(harmonic)) & MASK;
            }
        }
        while highest.get(next_table) == Some(&harmonic) {
            snapshots.extend_from_slice(&sum);
            next_table = next_table.saturating_add(1);
        }
    }
    // The peak over *every* table, not just the fullest: a short partial sum overshoots more than
    // a long one (Gibbs: 1 + 1/3 of a square peaks 2% above the full series), and a table above
    // ±1 would be clipped by the master clamp, which creates the aliasing the tables avoid.
    let peak = snapshots
        .iter()
        .fold(0.0_f64, |peak, value| peak.max(value.abs()));
    let scale = if peak > 0.0 { 1.0 / peak } else { 1.0 };
    let mut out = Vec::with_capacity(TABLE_COUNT * STRIDE);
    for table in snapshots.as_chunks::<TABLE_SIZE>().0 {
        let converted: Vec<f32> = table.iter().map(|value| narrow(value * scale)).collect();
        let guard = converted.first().copied().unwrap_or(0.0);
        out.extend(converted);
        out.push(guard);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> Wavetables {
        Wavetables::new()
    }

    #[test]
    fn the_ladder_runs_from_one_to_five_hundred_and_twelve_in_thirds_of_an_octave() {
        let ladder = harmonic_ladder();
        assert_eq!(&ladder[..10], &[1, 1, 2, 2, 3, 3, 4, 5, 6, 8]);
        assert_eq!(ladder[TABLE_COUNT - 1], 512);
        assert!(ladder.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(ladder.iter().all(|h| *h <= MAX_HARMONIC));
        assert_eq!(usize::from(MAX_HARMONIC).checked_mul(8), Some(TABLE_SIZE));
    }

    #[test]
    fn every_table_has_a_guard_sample_and_none_exceeds_one_while_the_loudest_peaks_at_one() {
        let tables = tables();
        for shape in Shape::ALL {
            let mut loudest = 0.0_f32;
            for index in 0..TABLE_COUNT {
                let table = tables.table(shape, index);
                assert_eq!(table.len(), TABLE_SIZE + 1);
                assert_eq!(table[0].to_bits(), table[TABLE_SIZE].to_bits());
                let peak = table
                    .iter()
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                assert!(
                    peak <= 1.0 + 1e-6,
                    "{shape:?} table {index} peaks at {peak}"
                );
                loudest = loudest.max(peak);
            }
            assert!(
                (loudest - 1.0).abs() < 1e-5,
                "{shape:?} loudest peak {loudest}"
            );
        }
        assert_eq!(tables.table(Shape::Saw, TABLE_COUNT).len(), 0);
    }

    #[test]
    fn the_sine_table_is_one_cycle_of_a_sine() {
        let tables = tables();
        let sine = tables.sine();
        assert_eq!(sine.len(), TABLE_SIZE + 1);
        assert!(sine[0].abs() < 1e-6);
        // A quarter and three quarters of the 4096-entry cycle.
        assert!((sine[1024] - 1.0).abs() < 1e-6);
        assert!((sine[3072] + 1.0).abs() < 1e-6);
        assert_eq!(tables.table(Shape::Sine, 0), tables.table(Shape::Sine, 5));
    }

    /// The size of harmonic `harmonic` in a table, by correlating with a sine of that harmonic.
    fn harmonic_size(table: &[f32], harmonic: usize) -> f64 {
        let size = f64::from(u32::try_from(TABLE_SIZE).unwrap());
        let mut sum = 0.0_f64;
        for (index, sample) in table.iter().take(TABLE_SIZE).enumerate() {
            let phase = u32::try_from(harmonic.wrapping_mul(index) % TABLE_SIZE).unwrap();
            let angle = 2.0 * core::f64::consts::PI * f64::from(phase) / size;
            sum += f64::from(*sample) * libm::sin(angle);
        }
        (2.0 * sum / size).abs()
    }

    /// Checks one table: nothing above its limit, and (for the saw) the limit itself present.
    fn table_is_band_limited(tables: &Wavetables, shape: Shape, index: usize) -> bool {
        let limit = usize::from(tables.highest_harmonic(index).unwrap());
        let table = tables.table(shape, index);
        let silent_above = [limit + 1, limit + 2, limit + 40, 1000, 2047]
            .iter()
            .all(|above| harmonic_size(table, *above) < 1e-4);
        let present_at_limit = shape != Shape::Saw || harmonic_size(table, limit) > 1e-4;
        silent_above && present_at_limit
    }

    #[test]
    fn a_table_holds_no_harmonic_above_its_limit_and_does_hold_the_ones_below() {
        let tables = tables();
        for shape in [Shape::Square, Shape::Saw, Shape::Triangle] {
            for index in [0, 5, 12, 20, TABLE_COUNT - 1] {
                assert!(
                    table_is_band_limited(&tables, shape, index),
                    "{shape:?} table {index}"
                );
            }
        }
    }

    #[test]
    fn harmonic_series_match_the_shapes() {
        let tables = tables();
        let top = |shape| tables.table(shape, TABLE_COUNT - 1);
        // Square: odd harmonics at 1/h. Triangle: odd at 1/h². Saw: all at 1/h. Sine: just one.
        let ratio = |shape, h: usize| harmonic_size(top(shape), h) / harmonic_size(top(shape), 1);
        assert!((ratio(Shape::Square, 3) - 1.0 / 3.0).abs() < 1e-3);
        assert!(ratio(Shape::Square, 2) < 1e-4);
        assert!((ratio(Shape::Triangle, 3) - 1.0 / 9.0).abs() < 1e-3);
        assert!((ratio(Shape::Saw, 2) - 0.5).abs() < 1e-3);
        assert!(ratio(Shape::Sine, 2) < 1e-4);
    }

    #[test]
    fn table_selection_keeps_every_harmonic_below_nyquist() {
        let tables = tables();
        mt_proptest::check!(
            "synth_output_nyquist_invariant",
            |source| {
                let rate = *source
                    .choose(&[22_050.0_f32, 44_100.0, 48_000.0, 96_000.0])
                    .unwrap_or(&48_000.0);
                let fraction =
                    f32::from(u16::try_from(source.i64_in(1, 9_999)).unwrap_or(1)) / 10_000.0;
                (rate, rate / 2.0 * fraction, source.usize_in(0, 3))
            },
            |(rate, frequency, shape)| {
                let nyquist = rate / 2.0;
                let Some(index) = tables.table_index_for(*frequency, *rate) else {
                    return false;
                };
                let highest = f32::from(tables.highest_harmonic(index).unwrap());
                let largest_possible = index + 1 == TABLE_COUNT
                    || tables
                        .highest_harmonic(index + 1)
                        .is_some_and(|next| f32::from(next) * frequency > nyquist);
                let table = tables.table(Shape::ALL[*shape], index);
                highest * frequency <= nyquist
                    && largest_possible
                    && highest <= f32::from(MAX_HARMONIC)
                    && table.len() == TABLE_SIZE + 1
            }
        );
    }

    #[test]
    fn every_table_respects_the_table_nyquist_limit() {
        let tables = tables();
        assert!((0..TABLE_COUNT).all(|index| {
            tables
                .highest_harmonic(index)
                .is_some_and(|h| h <= MAX_HARMONIC)
        }));
        assert_eq!(tables.highest_harmonic(TABLE_COUNT), None);
    }

    #[test]
    fn silent_frequencies_have_no_table() {
        let tables = tables();
        assert_eq!(tables.table_index_for(24_000.0, 48_000.0), None);
        assert_eq!(tables.table_index_for(30_000.0, 48_000.0), None);
        assert_eq!(tables.table_index_for(0.0, 48_000.0), None);
        assert_eq!(tables.table_index_for(-5.0, 48_000.0), None);
        assert_eq!(tables.table_index_for(f32::NAN, 48_000.0), None);
        assert!(tables.table_index_for(23_999.0, 48_000.0).is_some());
        // A very low note uses the fullest table.
        assert_eq!(
            tables.table_index_for(20.0, 48_000.0),
            Some(TABLE_COUNT - 1)
        );
        // Middle C at 48 kHz: 261.6 Hz allows 91 harmonics, so the table with 90 or fewer.
        let index = tables.table_index_for(261.63, 48_000.0).unwrap();
        assert_eq!(tables.highest_harmonic(index), Some(81));
    }
}
