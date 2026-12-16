//! Band-limited wavetable storage and shape harmonic series.

use alloc::vec::Vec;

use super::builder::TableBuilder;
use super::families::WaveFamily;
use super::kernel::Kernel;
use super::levels::Levels;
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

/// The wave shapes that can be morphed between, in morph order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
    pub(super) fn amplitude(self, harmonic: u16) -> f64 {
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
    /// The frames of the families built on demand, each `frames × TABLE_COUNT` tables of `STRIDE`
    /// samples, flat; empty until the family is first asked for.
    families: [Vec<f32>; 3],
    /// Whether each of those families has been built (its storage may exist before).
    built: [bool; 3],
    /// Each table's loudness gain, applied as it is read.
    levels: Levels,
    highest: [u16; TABLE_COUNT],
    /// The summation kernel the tables were built with.
    kernel: Kernel,
}

/// The highest harmonic of each table: `round(2^(k/3))`, so 1, 1, 2, 2, 3, 3, 4, 5, 6, 8 … 512.
pub(super) fn harmonic_ladder() -> [u16; TABLE_COUNT] {
    let mut ladder = [1_u16; TABLE_COUNT];
    for (step, slot) in ladder.iter_mut().enumerate() {
        let exponent = index_to_f64(step) / 3.0;
        let value = libm::round(libm::pow(2.0, exponent));
        *slot = u16::try_from(floor_index(value)).unwrap_or(MAX_HARMONIC).min(MAX_HARMONIC);
    }
    ladder
}

impl Default for Wavetables {
    /// The Dirichlet kernel's tables.
    fn default() -> Self {
        Self::new(Kernel::default())
    }
}

impl Wavetables {
    /// Builds every table of `kernel`, all at once. This is the expensive step: it runs in
    /// `Synth::new`, never while rendering (a later switch is built in steps, `TableBuilder`).
    #[must_use]
    pub fn new(kernel: Kernel) -> Self {
        let mut tables = Self::empty(kernel);
        TableBuilder::new(kernel).finish(&mut tables);
        tables
    }

    /// Tables of silence, allocated and ready for a [`TableBuilder`] to fill. Only the sine
    /// cycle, which does not depend on the kernel, is written.
    #[must_use]
    pub(crate) fn empty(kernel: Kernel) -> Self {
        let sine: Vec<f32> = (0..STRIDE)
            .map(|index| {
                let cycle = index_to_f64(index) / index_to_f64(TABLE_SIZE);
                narrow(libm::sin(2.0 * core::f64::consts::PI * cycle))
            })
            .collect();
        Self {
            sine,
            tables: alloc::vec![0.0; ALL_TABLES_LEN],
            families: [Vec::new(), Vec::new(), Vec::new()],
            built: [false; 3],
            levels: Levels::new(),
            highest: harmonic_ladder(),
            kernel,
        }
    }

    /// Gives an on-demand family its storage (silence), if it has none. **This allocates**: the
    /// host calls it when a patch first asks for the family (`Synth::set_patch`), never while
    /// rendering.
    pub(crate) fn allocate(&mut self, family: WaveFamily) {
        let Some(slot) = family.extra_index().and_then(|index| self.families.get_mut(index)) else {
            return;
        };
        if slot.is_empty() {
            *slot = alloc::vec![0.0; family.frames().saturating_mul(TABLE_COUNT).saturating_mul(STRIDE)];
        }
        self.levels.allocate(family);
    }

    /// Each table's loudness gain, to be applied as it is read.
    pub(crate) const fn levels(&self) -> &Levels {
        &self.levels
    }

    /// Whether the family's tables are built and can be read (the classic shapes always are).
    pub(crate) fn is_built(&self, family: WaveFamily) -> bool {
        family
            .extra_index()
            .is_none_or(|index| self.built.get(index).copied().unwrap_or(false))
    }

    /// Marks an on-demand family built, or not (a build of it starts again).
    pub(super) fn set_built(&mut self, family: WaveFamily, built: bool) {
        if let Some(slot) = family.extra_index().and_then(|index| self.built.get_mut(index)) {
            *slot = built;
        }
    }

    /// Table `index` of frame `frame` of `family`: `TABLE_SIZE + 1` samples. Empty if the family
    /// is not built, or `frame` or `index` is out of range.
    #[must_use]
    pub fn frame_table(&self, family: WaveFamily, frame: usize, index: usize) -> &[f32] {
        if !self.is_built(family) {
            return &[];
        }
        Self::table_range(frame, index)
            .and_then(|range| self.storage(family).and_then(|samples| samples.get(range)))
            .unwrap_or(&[])
    }

    /// The samples of every frame of `family`.
    fn storage(&self, family: WaveFamily) -> Option<&Vec<f32>> {
        family
            .extra_index()
            .map_or(Some(&self.tables), |extra| self.families.get(extra))
    }

    /// The samples of every frame of `family`, to write.
    fn storage_mut(&mut self, family: WaveFamily) -> Option<&mut Vec<f32>> {
        family
            .extra_index()
            .map_or(Some(&mut self.tables), |extra| self.families.get_mut(extra))
    }

    /// The summation kernel these tables were built with.
    #[must_use]
    pub const fn kernel(&self) -> Kernel {
        self.kernel
    }

    /// Stamps the summation kernel once a [`TableBuilder`] finishes populating every table.
    pub(super) const fn set_kernel(&mut self, kernel: Kernel) {
        self.kernel = kernel;
    }

    /// Scales `source` by `scale`, narrows into table `index` of frame `frame` of `family`, and
    /// sets the guard sample and the table's loudness gain and ceiling. Does nothing if the family has
    /// no storage.
    pub(super) fn write_scaled_table(
        &mut self,
        (family, frame): (WaveFamily, usize),
        index: usize,
        source: &[f64],
        (scale, gain): (f64, f64),
    ) {
        let Some(range) = Self::table_range(frame, index) else {
            return;
        };
        let Some(out) = self.storage_mut(family).and_then(|samples| samples.get_mut(range)) else {
            return;
        };
        let mut peak = 0.0_f32;
        for (slot, value) in out.iter_mut().zip(source) {
            *slot = narrow(value * scale);
            peak = peak.max(slot.abs());
        }
        let guard = out.first().copied().unwrap_or(0.0);
        if let Some(last) = out.get_mut(TABLE_SIZE) {
            *last = guard;
        }
        self.levels.set((family, frame), index, (narrow(gain), peak));
    }

    /// Copies every table of frame `frame` of `family`, with their gains and ceilings, from `source`.
    /// Returns `false` if either set has no storage for the frame.
    pub(super) fn copy_frame(&mut self, source: &Self, (family, frame): (WaveFamily, usize)) -> bool {
        let (Some(first), Some(last)) = (Self::table_range(frame, 0), Self::table_range(frame, TABLE_COUNT - 1)) else {
            return false;
        };
        let range = first.start..last.end;
        let from = source.storage(family).and_then(|samples| samples.get(range.clone()));
        let (Some(from), Some(to)) = (from, self.storage_mut(family).and_then(|samples| samples.get_mut(range))) else {
            return false;
        };
        to.copy_from_slice(from);
        self.levels.copy_row(&source.levels, (family, frame))
    }

    /// Flat index range for table `index` of frame `frame`, or `None` if `index` is out of range.
    const fn table_range(frame: usize, index: usize) -> Option<core::ops::Range<usize>> {
        if index >= TABLE_COUNT {
            return None;
        }
        let Some(from) = frame.saturating_mul(TABLE_COUNT).saturating_add(index).checked_mul(STRIDE) else {
            return None;
        };
        let Some(to) = from.checked_add(STRIDE) else {
            return None;
        };
        Some(from..to)
    }

    /// Whether every sample and gain of the classic shapes of both sets is equal bit for bit.
    #[cfg(test)]
    pub(crate) fn same_samples(&self, other: &Self) -> bool {
        self.levels.same_classic(&other.levels)
            && self.tables.len() == other.tables.len()
            && self
                .tables
                .iter()
                .zip(&other.tables)
                .all(|(left, right)| left.to_bits() == right.to_bits())
    }

    /// The largest difference between a sample or a gain of these tables and the same of `other`'s.
    #[cfg(test)]
    pub(crate) fn largest_difference(&self, other: &Self) -> f32 {
        self.tables
            .iter()
            .zip(&other.tables)
            .map(|(left, right)| (left - right).abs())
            .fold(self.levels.largest_difference(&other.levels), f32::max)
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
        Self::table_range(shape.position(), index)
            .and_then(|range| self.tables.get(range))
            .unwrap_or(&[])
    }

    /// One sine cycle with a guard sample.
    #[must_use]
    pub fn sine(&self) -> &[f32] {
        &self.sine
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> Wavetables {
        Wavetables::default()
    }

    /// Every kernel's tables, built once and shared by the tests over all of them.
    fn every_kernel() -> Vec<Wavetables> {
        Kernel::ALL.into_iter().map(Wavetables::new).collect()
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

    /// Every table of `shape` has its guard sample and none exceeds one, and the loudest peaks at one.
    /// The sine's tables peak at exactly one and keep a gain of exactly one: theirs is the loudness the
    /// others are brought to (`leveling.rs`), bit for bit.
    fn assert_peak_rule(tables: &Wavetables, shape: Shape) {
        let kernel = tables.kernel();
        let peaks: Vec<f32> = (0..TABLE_COUNT)
            .map(|index| {
                let table = tables.table(shape, index);
                assert_eq!(table.len(), TABLE_SIZE + 1);
                assert_eq!(table[0].to_bits(), table[TABLE_SIZE].to_bits());
                table.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
            })
            .collect();
        assert!(
            peaks.iter().all(|peak| *peak <= 1.0 + 1e-6),
            "{kernel:?} {shape:?}: {peaks:?}"
        );
        let loudest = peaks.iter().fold(0.0_f32, |loudest, peak| loudest.max(*peak));
        assert!((loudest - 1.0).abs() < 1e-5, "{kernel:?} {shape:?} loudest peak {loudest}");
        if shape == Shape::Sine {
            let levels = tables.levels();
            let gain = |hz: f32| levels.gain((WaveFamily::Classic, 0), levels.level_at(hz), 0);
            assert!(
                peaks.iter().all(|peak| peak.to_bits() == 1.0_f32.to_bits()),
                "{kernel:?}: {peaks:?}"
            );
            assert!(
                [20.0, 261.63, 4000.0, 20_000.0]
                    .into_iter()
                    .all(|hz| gain(hz).to_bits() == 1.0_f32.to_bits())
            );
        }
    }

    #[test]
    fn under_every_kernel_no_table_exceeds_one_and_the_loudest_of_each_shape_peaks_at_one() {
        for tables in every_kernel() {
            assert_eq!(tables.table(Shape::Saw, TABLE_COUNT).len(), 0);
            for shape in Shape::ALL {
                assert_peak_rule(&tables, shape);
            }
        }
    }

    /// Some tables of the three odd-or-all shapes hold nothing above their limit.
    fn assert_band_limited(tables: &Wavetables) {
        let cases = [Shape::Square, Shape::Saw, Shape::Triangle]
            .into_iter()
            .flat_map(|shape| [0, 5, 12, 20, TABLE_COUNT - 1].into_iter().map(move |index| (shape, index)));
        for (shape, index) in cases {
            assert!(
                table_is_band_limited(tables, shape, index),
                "{:?} {shape:?} table {index}",
                tables.kernel()
            );
        }
    }

    #[test]
    fn under_every_kernel_a_table_holds_no_harmonic_above_its_limit() {
        for tables in every_kernel() {
            assert_band_limited(&tables);
        }
    }

    #[test]
    fn the_sine_is_the_same_under_every_kernel_and_a_fundamental_only_table_is_always_a_sine() {
        let all = every_kernel();
        let first = &all[0];
        for other in &all {
            for index in 0..TABLE_COUNT {
                assert_eq!(first.table(Shape::Sine, index), other.table(Shape::Sine, index));
            }
            // Before the shape's peak rule the tables with one harmonic are equal; that rule
            // then scales them by a kernel-dependent factor, so they stay proportional.
            for shape in [Shape::Triangle, Shape::Square, Shape::Saw] {
                let table = other.table(shape, 0);
                let sine = other.table(Shape::Sine, 0);
                let scale = table[1024] / sine[1024];
                assert!(scale > 0.0 && scale <= 1.0 + 1e-6, "{scale}");
                assert!(
                    table.iter().zip(sine).all(|(a, b)| (a - scale * b).abs() < 1e-6),
                    "{:?} {shape:?}",
                    other.kernel()
                );
            }
        }
    }

    /// The largest sample of `shape`'s sum of harmonics 1..=`highest` with the kernel's raw
    /// weights (not normalized), over a fine grid, divided by the ideal waveform's peak.
    fn raw_peak_over_ideal(kernel: Kernel, shape: Shape, highest: u16) -> f64 {
        let size = 4096_usize;
        let mut peak = 0.0_f64;
        for step in 0..size {
            let angle = 2.0 * core::f64::consts::PI * index_to_f64(step) / index_to_f64(size);
            let sum: f64 = (1..=highest)
                .map(|harmonic| {
                    shape.amplitude(harmonic) * kernel.raw_weight(harmonic, highest) * libm::sin(f64::from(harmonic) * angle)
                })
                .sum();
            peak = peak.max(sum.abs());
        }
        // A square's ideal peak is π/4 and a saw's is π/2 (the series of ±1/h).
        let ideal = match shape {
            Shape::Square => core::f64::consts::FRAC_PI_4,
            Shape::Sine | Shape::Triangle | Shape::Saw => core::f64::consts::FRAC_PI_2,
        };
        peak / ideal
    }

    /// Fejér and Jackson stay within the ideal waveform; the other tapers overshoot less than
    /// the plain sum, which rings.
    fn assert_overshoot_order(shape: Shape, highest: u16) {
        let dirichlet = raw_peak_over_ideal(Kernel::Dirichlet, shape, highest);
        assert!(
            dirichlet > 1.05,
            "{shape:?} {highest}: Dirichlet {dirichlet} should overshoot"
        );
        for kernel in [Kernel::Fejer, Kernel::Jackson] {
            let ratio = raw_peak_over_ideal(kernel, shape, highest);
            assert!(ratio <= 1.0 + 1e-9, "{kernel:?} {shape:?} {highest}: {ratio}");
        }
        for kernel in [Kernel::Lanczos, Kernel::RaisedCosine, Kernel::Gaussian] {
            let ratio = raw_peak_over_ideal(kernel, shape, highest);
            assert!(
                ratio < dirichlet,
                "{kernel:?} {shape:?} {highest}: {ratio} against {dirichlet}"
            );
        }
    }

    #[test]
    fn positive_kernels_do_not_overshoot_and_the_others_overshoot_less_than_dirichlet() {
        for shape in [Shape::Square, Shape::Saw] {
            for highest in [8_u16, 32, 128] {
                assert_overshoot_order(shape, highest);
            }
        }
    }

    /// Prints the overshoot of every kernel at a few table sizes, for the plan's Done notes:
    /// `cargo test -p bandtable overshoot_table -- --ignored --nocapture`.
    #[test]
    #[ignore = "prints measurements for the plan; asserts nothing"]
    #[expect(clippy::print_stderr, reason = "the point of this test is to print its measurements")]
    fn overshoot_table() {
        let cases = [Shape::Square, Shape::Saw]
            .into_iter()
            .flat_map(|shape| [8_u16, 32, 128, 512].into_iter().map(move |top| (shape, top)));
        for (shape, highest) in cases {
            let row: Vec<alloc::string::String> = Kernel::ALL
                .into_iter()
                .map(|kernel| {
                    let ratio = raw_peak_over_ideal(kernel, shape, highest);
                    format!("{} {:+.2}%", kernel.key(), (ratio - 1.0) * 100.0)
                })
                .collect();
            std::eprintln!("{shape:?} M={highest}: {}", row.join(", "));
        }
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
        // A tapered kernel leaves almost nothing at the limit itself (Fejér keeps 1/(L) of it),
        // so only the plain sum is expected to hold the limit at a measurable size.
        let present_at_limit = shape != Shape::Saw
            || if tables.kernel() == Kernel::Dirichlet {
                // A saw's harmonic at the limit is 1/limit of its fundamental.
                harmonic_size(table, limit) > 0.5 * harmonic_size(table, 1) / index_to_f64(limit)
            } else {
                harmonic_size(table, 1) > 1e-3
            };
        silent_above && present_at_limit
    }

    #[test]
    fn a_table_holds_no_harmonic_above_its_limit_and_does_hold_the_ones_below() {
        let tables = tables();
        for shape in [Shape::Square, Shape::Saw, Shape::Triangle] {
            for index in [0, 5, 12, 20, TABLE_COUNT - 1] {
                assert!(table_is_band_limited(&tables, shape, index), "{shape:?} table {index}");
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
        bandtable_proptest::check!(
            "synth_output_nyquist_invariant",
            |source| {
                let rate = *source
                    .choose(&[22_050.0_f32, 44_100.0, 48_000.0, 96_000.0])
                    .unwrap_or(&48_000.0);
                let fraction = f32::from(u16::try_from(source.i64_in(1, 9_999)).unwrap_or(1)) / 10_000.0;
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
        assert!((0..TABLE_COUNT).all(|index| { tables.highest_harmonic(index).is_some_and(|h| h <= MAX_HARMONIC) }));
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
        assert_eq!(tables.table_index_for(20.0, 48_000.0), Some(TABLE_COUNT - 1));
        // Middle C at 48 kHz: 261.6 Hz allows 91 harmonics, so the table with 90 or fewer.
        let index = tables.table_index_for(261.63, 48_000.0).unwrap();
        assert_eq!(tables.highest_harmonic(index), Some(81));
    }
}
