//! One wavetable from a spectrum, by one inverse FFT (plans/piano-voice.md, V.4).
//!
//! A table is a sine series, `x[i] = Σ a(h)·sin(2π·h·i/N)` over the harmonics `h` up to the table's
//! highest. That is the imaginary part of `Σ a(h)·e^{i2π·h·i/N}`, the inverse DFT of an array
//! with `a(h)` at bin `h` and zero elsewhere. A complex FFT of `N = 4,096` takes about 25 thousand
//! butterflies, where adding the harmonics one by one takes `N` multiply-adds per harmonic: about
//! 2 million for a table of 500.
//!
//! **Kernel weights.** The summation kernel (P.13) is a gain on each harmonic that depends on the
//! table's highest harmonic, so it multiplies the amplitude before the transform. The transform is
//! linear, so this is the same as weighting each sine in the sum: every kernel works for every
//! spectrum, and a table is the same whether its harmonics are summed or transformed.
//!
//! **Shared phases, and crossfades.** Every spectrum here is a sine series, so all of them share
//! the same phase for each harmonic. Because the transform is linear, crossfading two tables with
//! the same highest harmonic is exactly the table of the interpolated spectrum, and a morph
//! between frames never dips. (A spectrum that is not a classic shape will spread its phases to keep
//! its peaks low, Schroeder-style; that comes with the first such spectrum, V.5.)
//!
//! Everything is `f64` and the scratch is allocated once in [`Synthesis::new`].

use alloc::vec::Vec;

use libm::{cos, sin};

use super::kernel::Kernel;
use super::tables::{MAX_HARMONIC, TABLE_SIZE};
use crate::cast::index_to_f64;

/// How far to shift a reversed index to reverse only the bits of an index below [`TABLE_SIZE`].
const REVERSE_SHIFT: u32 = usize::BITS - TABLE_SIZE.trailing_zeros();

/// The scratch of the transform: the real and imaginary parts of the bins, and the twiddle factors
/// `e^{i2π·k/N}` for `k` below `N/2`, laid out stage by stage: a block of length `2h` takes the `h`
/// factors from `h − 1` on, `e^{i2π·j/(2h)}` for `j` below `h`, so its butterflies read them in order.
#[derive(Debug)]
pub(super) struct Synthesis {
    real: Vec<f64>,
    imaginary: Vec<f64>,
    cosines: Vec<f64>,
    sines: Vec<f64>,
}

impl Synthesis {
    /// The scratch and the twiddle factors. This allocates; nothing after it does.
    pub(super) fn new() -> Self {
        let twiddle = |function: fn(f64) -> f64| -> Vec<f64> {
            let factors: Vec<f64> = (0..TABLE_SIZE >> 1)
                .map(|bin| function(2.0 * core::f64::consts::PI * index_to_f64(bin) / index_to_f64(TABLE_SIZE)))
                .collect();
            let halves = core::iter::successors(Some(1_usize), |half| Some(half << 1)).take_while(|half| *half < TABLE_SIZE);
            halves
                .flat_map(|half| factors.iter().step_by(TABLE_SIZE.div_euclid(half << 1)).take(half).copied())
                .collect()
        };
        Self {
            real: alloc::vec![0.0; TABLE_SIZE],
            imaginary: alloc::vec![0.0; TABLE_SIZE],
            cosines: twiddle(cos),
            sines: twiddle(sin),
        }
    }

    /// Writes into `out` (`TABLE_SIZE` long) the series `Σ s(h)·sin(2π·h·i/N) + c(h)·cos(2π·h·i/N)`,
    /// where `coefficient(h)` is `(s(h), c(h))` times `kernel`'s weight for a table whose highest
    /// harmonic is `highest`. A shape with only sines (the classic ones) has `c = 0`; a shape with
    /// phases of its own (a hard-synced saw) uses both.
    pub(super) fn table(
        &mut self,
        coefficient: impl Fn(u16) -> (f64, f64),
        (kernel, highest): (Kernel, u16),
        out: &mut [f64],
    ) {
        let top = highest.min(MAX_HARMONIC);
        // Every bin is below `span`, so after the bit reversal each one starts a run of `run` slots
        // whose others are zero, and the first stages only copy it across its run: it is written
        // there at once, and the transform starts at the first stage that adds (V.4; the run of a
        // table of 8 harmonics is 256, so it takes 4 stages of 12).
        let span = usize::from(top).saturating_add(1).next_power_of_two();
        let run = TABLE_SIZE >> span.trailing_zeros();
        self.real.fill(0.0);
        self.imaginary.fill(0.0);
        for harmonic in 1..=top {
            let weight = kernel.weight(harmonic, highest);
            let (sine, cosine) = coefficient(harmonic);
            let at = reversed(usize::from(harmonic));
            let slots = at..at.saturating_add(run);
            if let (Some(real), Some(imaginary)) = (self.real.get_mut(slots.clone()), self.imaginary.get_mut(slots)) {
                real.fill(sine * weight);
                imaginary.fill(cosine * weight);
            }
        }
        self.stages(run << 1);
        for (slot, value) in out.iter_mut().zip(&self.imaginary) {
            *slot = *value;
        }
    }

    /// The size of each harmonic in `samples` (a table and its guard sample), for harmonics `0` to
    /// `TABLE_SIZE / 2`: a sine of amplitude `a` at harmonic `h` is `a` at bin `h`. For tests.
    #[cfg(test)]
    pub(super) fn magnitudes(&mut self, samples: &[f32]) -> Vec<f64> {
        for (slot, sample) in self.real.iter_mut().zip(samples) {
            *slot = f64::from(*sample);
        }
        self.imaginary.fill(0.0);
        self.transform();
        let half = TABLE_SIZE >> 1;
        self.real
            .iter()
            .zip(&self.imaginary)
            .take(half)
            .map(|(real, imaginary)| libm::sqrt(real * real + imaginary * imaginary) / index_to_f64(half))
            .collect()
    }

    /// The inverse DFT of the bins, in place: `Σ c[k]·e^{+i2π·k·n/N}`. A radix-2 decimation in
    /// time over a bit-reversed array.
    #[cfg(test)]
    fn transform(&mut self) {
        for index in 0..TABLE_SIZE {
            let reversed = reversed(index);
            if reversed > index {
                self.real.swap(index, reversed);
                self.imaginary.swap(index, reversed);
            }
        }
        self.stages(2);
    }

    /// The stages of the transform from blocks of `length` (a power of two) up, over the bit-reversed
    /// array.
    fn stages(&mut self, mut length: usize) {
        while length <= TABLE_SIZE {
            let half = length >> 1;
            let factors = half.saturating_sub(1)..length.saturating_sub(1);
            let (Some(cosines), Some(sines)) = (self.cosines.get(factors.clone()), self.sines.get(factors)) else {
                return;
            };
            for (real, imaginary) in self
                .real
                .chunks_exact_mut(length)
                .zip(self.imaginary.chunks_exact_mut(length))
            {
                combine((real, imaginary), (cosines, sines));
            }
            length <<= 1;
        }
    }
}

/// `index` (below [`TABLE_SIZE`]) with its bits reversed.
const fn reversed(index: usize) -> usize {
    index.reverse_bits() >> REVERSE_SHIFT
}

/// Joins the two halves of a block, each already a transform of its own, into the transform of the
/// block: the butterflies of one stage, with this block length's twiddle factors.
fn combine((real, imaginary): (&mut [f64], &mut [f64]), (cosines, sines): (&[f64], &[f64])) {
    let half = real.len() >> 1;
    let ((real_low, real_high), (imaginary_low, imaginary_high)) = (real.split_at_mut(half), imaginary.split_at_mut(half));
    let twiddles = cosines.iter().zip(sines);
    let pairs = real_low
        .iter_mut()
        .zip(real_high.iter_mut())
        .zip(imaginary_low.iter_mut().zip(imaginary_high.iter_mut()));
    for ((real_pair, imaginary_pair), twiddle) in pairs.zip(twiddles) {
        butterfly(real_pair, imaginary_pair, twiddle);
    }
}

/// One butterfly: the pair `(a, b)` becomes `(a + w·b, a − w·b)` for the twiddle factor `w`, in
/// real and imaginary parts.
fn butterfly(
    (real_a, real_b): (&mut f64, &mut f64),
    (imaginary_a, imaginary_b): (&mut f64, &mut f64),
    (cosine, sine): (&f64, &f64),
) {
    let turned_real = cosine * *real_b - sine * *imaginary_b;
    let turned_imaginary = cosine * *imaginary_b + sine * *real_b;
    *real_b = *real_a - turned_real;
    *imaginary_b = *imaginary_a - turned_imaginary;
    *real_a += turned_real;
    *imaginary_a += turned_imaginary;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sum of the sines, harmonic by harmonic, the way tables were built before the transform.
    fn summed(amplitude: &impl Fn(u16) -> f64, kernel: Kernel, highest: u16) -> Vec<f64> {
        (0..TABLE_SIZE)
            .map(|index| {
                (1..=highest)
                    .map(|harmonic| {
                        let angle =
                            2.0 * core::f64::consts::PI * f64::from(harmonic) * index_to_f64(index) / index_to_f64(TABLE_SIZE);
                        amplitude(harmonic) * kernel.weight(harmonic, highest) * sin(angle)
                    })
                    .sum()
            })
            .collect()
    }

    /// Amplitudes from a list, harmonic 1 first; harmonics past its end are silent.
    fn from_list(list: &[f64]) -> impl Fn(u16) -> f64 + '_ {
        move |harmonic| list.get(usize::from(harmonic).wrapping_sub(1)).copied().unwrap_or(0.0)
    }

    #[test]
    fn a_table_by_transform_equals_the_table_by_summing_for_random_spectra_and_every_kernel() {
        bandtable_proptest::check!(
            "synthesis_equals_summation",
            |source| (
                source.vec_of(0, 130, |s| f64::from(s.i32_in(-1000, 1000)) / 1000.0),
                source.usize_in(0, Kernel::ALL.len() - 1),
                source.usize_in(1, 130),
            ),
            |(list, kernel, highest)| {
                let kernel = Kernel::ALL[*kernel];
                let highest = u16::try_from(*highest).unwrap_or(1);
                let amplitude = from_list(list);
                let mut out = alloc::vec![0.0; TABLE_SIZE];
                Synthesis::new().table(|harmonic| (amplitude(harmonic), 0.0), (kernel, highest), &mut out);
                let expected = summed(&amplitude, kernel, highest);
                out.iter().zip(&expected).all(|(a, b)| (a - b).abs() < 1e-9)
            }
        );
    }

    /// The table by the full transform: every bin in place, every stage run.
    fn transformed(coefficient: &impl Fn(u16) -> (f64, f64), kernel: Kernel, highest: u16) -> Vec<f64> {
        let mut synthesis = Synthesis::new();
        for harmonic in 1..=highest.min(MAX_HARMONIC) {
            let weight = kernel.weight(harmonic, highest);
            let (sine, cosine) = coefficient(harmonic);
            synthesis.real[usize::from(harmonic)] = sine * weight;
            synthesis.imaginary[usize::from(harmonic)] = cosine * weight;
        }
        synthesis.transform();
        synthesis.imaginary
    }

    /// The pruned transform skips only stages that copy, so it adds the same numbers in the same order.
    /// Compared as numbers: a bin of exactly −0.0 may come out as +0.0 in one transform and −0.0 in the other.
    #[test]
    fn the_pruned_transform_equals_the_full_transform_exactly() {
        bandtable_proptest::check!(
            "synthesis_pruned_is_full",
            |source| (
                source.vec_of(0, 520, |s| (
                    f64::from(s.i32_in(-1000, 1000)) / 1000.0,
                    f64::from(s.i32_in(-1000, 1000)) / 1000.0
                )),
                source.usize_in(0, Kernel::ALL.len() - 1),
                source.usize_in(0, usize::from(MAX_HARMONIC) + 8),
            ),
            |(list, kernel, highest)| {
                let kernel = Kernel::ALL[*kernel];
                let highest = u16::try_from(*highest).unwrap();
                let coefficient = |h: u16| list.get(usize::from(h).wrapping_sub(1)).copied().unwrap_or((0.0, 0.0));
                let mut out = alloc::vec![0.0; TABLE_SIZE];
                Synthesis::new().table(coefficient, (kernel, highest), &mut out);
                out == transformed(&coefficient, kernel, highest)
            }
        );
    }

    #[test]
    fn a_table_holds_no_harmonic_above_its_highest_and_the_rest_at_their_weights() {
        let mut synthesis = Synthesis::new();
        let list: Vec<f64> = (1..=40).map(|harmonic| 1.0 / f64::from(harmonic)).collect();
        let mut out = alloc::vec![0.0; TABLE_SIZE];
        let amplitude = from_list(&list);
        synthesis.table(|harmonic| (amplitude(harmonic), 0.0), (Kernel::Fejer, 20), &mut out);
        // The transform of the table: a sine of amplitude a at bin h has magnitude a·N/2 there.
        synthesis.real.copy_from_slice(&out);
        synthesis.imaginary.fill(0.0);
        synthesis.transform();
        let half = TABLE_SIZE >> 1;
        let magnitude = |bin: usize| {
            libm::sqrt(synthesis.real[bin] * synthesis.real[bin] + synthesis.imaginary[bin] * synthesis.imaginary[bin])
                / index_to_f64(half)
        };
        assert!(
            (1..=20).all(|h| (magnitude(h) - list[h - 1] * Kernel::Fejer.weight(u16::try_from(h).unwrap(), 20)).abs() < 1e-9)
        );
        assert!((21..half).all(|bin| magnitude(bin) < 1e-9), "nothing above the highest");
    }

    #[test]
    fn a_cosine_part_is_a_phase_of_its_own() {
        // sin(θ + φ) = cos φ · sin θ + sin φ · cos θ, so a harmonic with phase φ has these parts.
        let (phase, harmonic) = (0.7_f64, 3_u16);
        let mut synthesis = Synthesis::new();
        let mut out = alloc::vec![0.0; TABLE_SIZE];
        synthesis.table(
            |h| if h == harmonic { (cos(phase), sin(phase)) } else { (0.0, 0.0) },
            (Kernel::Dirichlet, 8),
            &mut out,
        );
        for (index, sample) in out.iter().enumerate() {
            let angle = 2.0 * core::f64::consts::PI * f64::from(harmonic) * index_to_f64(index) / index_to_f64(TABLE_SIZE);
            assert!((sample - sin(angle + phase)).abs() < 1e-9, "{index}");
        }
    }

    #[test]
    fn crossfading_two_tables_is_the_table_of_the_crossfaded_spectrum() {
        let mut synthesis = Synthesis::new();
        let first: Vec<f64> = (1_u16..=60).map(|h| f64::from(h.rem_euclid(7)) - 3.0).collect();
        let second: Vec<f64> = (1..=60).map(|h| 1.0 / f64::from(h)).collect();
        let weight = 0.3;
        let mixed: Vec<f64> = first
            .iter()
            .zip(&second)
            .map(|(a, b)| weight * a + (1.0 - weight) * b)
            .collect();
        let table = |list: &[f64], scratch: &mut Synthesis| {
            let mut out = alloc::vec![0.0; TABLE_SIZE];
            let amplitude = from_list(list);
            scratch.table(|harmonic| (amplitude(harmonic), 0.0), (Kernel::Jackson, 60), &mut out);
            out
        };
        let (a, b, both) = (
            table(&first, &mut synthesis),
            table(&second, &mut synthesis),
            table(&mixed, &mut synthesis),
        );
        assert!(
            a.iter()
                .zip(&b)
                .zip(&both)
                .all(|((a, b), both)| (weight * a + (1.0 - weight) * b - both).abs() < 1e-9)
        );
    }
}
