//! Builds the wavetables of one kernel in bounded steps (plans/player.md, P.13).
//!
//! Summing every table of every shape costs tens of millions of multiply-adds for a tapered
//! kernel, far too long for one render call. A [`TableBuilder`] does the same work as a series of
//! *rows*: one row is one 4,096-sample pass (adding one harmonic to a table, zeroing a table,
//! taking a table's peak, or scaling a table into the output). [`TableBuilder::step`] does at
//! most the number of rows it is given, so a host can spread a build over many render calls.
//! The eager build ([`TableBuilder::finish`]) is the same builder run to completion, so the two
//! results are identical bit for bit by construction.
//!
//! The work is done one shape at a time in a preallocated `f64` scratch area, then scaled and
//! narrowed into the output. Nothing here allocates after [`TableBuilder::new`].

use alloc::vec::Vec;

use super::kernel::Kernel;
use super::{
    MASK, MAX_HARMONIC, STRIDE, Shape, TABLE_COUNT, TABLE_SIZE, Wavetables, harmonic_ladder,
};
use crate::cast::narrow;

/// Where a build is within one shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Nothing done for this shape yet.
    Start,
    /// Summing harmonics into the scratch tables.
    Sum,
    /// Scaling the scratch tables into the output, one table per row.
    Narrow,
}

/// A build in progress.
#[derive(Debug)]
pub(crate) struct TableBuilder {
    kernel: Kernel,
    highest: [u16; TABLE_COUNT],
    /// One shape's tables as `f64`, before scaling: `TABLE_COUNT × TABLE_SIZE`.
    scratch: Vec<f64>,
    /// The Dirichlet kernel's running sum of harmonics, snapshotted into `scratch`.
    running: Vec<f64>,
    shape: usize,
    phase: Phase,
    /// The table being summed, or snapshotted next, or scaled next (by phase).
    table: usize,
    /// The harmonic added next (0 for a tapered table that has not been zeroed yet).
    harmonic: u16,
    /// The largest absolute sample over the tables of the shape so far.
    peak: f64,
    /// Rows done since [`TableBuilder::restart`], for tests and timing.
    rows: u64,
}

impl TableBuilder {
    /// A builder at the start of `kernel`'s tables. This allocates the scratch area (about
    /// 0.9 MB); everything after it does not.
    pub(crate) fn new(kernel: Kernel) -> Self {
        Self {
            kernel,
            highest: harmonic_ladder(),
            scratch: alloc::vec![0.0; TABLE_COUNT * TABLE_SIZE],
            running: alloc::vec![0.0; TABLE_SIZE],
            shape: 0,
            phase: Phase::Start,
            table: 0,
            harmonic: 0,
            peak: 0.0,
            rows: 0,
        }
    }

    /// Starts over on `kernel`. Allocates nothing.
    pub(crate) const fn restart(&mut self, kernel: Kernel) {
        self.kernel = kernel;
        self.shape = 0;
        self.phase = Phase::Start;
        self.table = 0;
        self.harmonic = 0;
        self.peak = 0.0;
        self.rows = 0;
    }

    /// The kernel being built.
    pub(crate) const fn kernel(&self) -> Kernel {
        self.kernel
    }

    /// Rows done since the build began.
    #[cfg(test)]
    pub(crate) const fn rows(&self) -> u64 {
        self.rows
    }

    /// Whether every table has been written.
    pub(crate) const fn is_done(&self) -> bool {
        self.shape >= Shape::ALL.len()
    }

    /// Runs the build to the end.
    pub(crate) fn finish(&mut self, target: &mut Wavetables) {
        while !self.step(target, usize::MAX) {}
    }

    /// Does at most `rows` rows of work into `target`. Returns `true` once every table is
    /// written (and then stamps `target` with the kernel); further calls do nothing.
    pub(crate) fn step(&mut self, target: &mut Wavetables, rows: usize) -> bool {
        let mut left = rows;
        while left > 0 && !self.is_done() {
            if self.advance(target) {
                left = left.saturating_sub(1);
                self.rows = self.rows.saturating_add(1);
            }
        }
        if self.is_done() {
            target.kernel = self.kernel;
        }
        self.is_done()
    }

    fn current_shape(&self) -> Shape {
        Shape::ALL.get(self.shape).copied().unwrap_or(Shape::Sine)
    }

    /// Does the next piece of work. Returns `true` if it cost a row; a harmonic with no
    /// amplitude in this shape (every even one of a square) is skipped for nothing, so a call
    /// that costs no row still makes progress.
    fn advance(&mut self, target: &mut Wavetables) -> bool {
        match self.phase {
            Phase::Start => {
                self.phase = Phase::Sum;
                self.table = 0;
                self.peak = 0.0;
                if self.kernel == Kernel::Dirichlet {
                    self.harmonic = 1;
                    self.running.fill(0.0);
                    true
                } else {
                    self.harmonic = 0;
                    false
                }
            }
            Phase::Sum if self.kernel == Kernel::Dirichlet => self.sum_running(target),
            Phase::Sum => self.sum_tapered(target),
            Phase::Narrow => {
                self.narrow_table(target);
                self.table = self.table.saturating_add(1);
                if self.table >= TABLE_COUNT {
                    self.shape = self.shape.saturating_add(1);
                    self.phase = Phase::Start;
                }
                true
            }
        }
    }

    /// The Dirichlet kernel: one running sum over the harmonics, snapshotted at each table's
    /// highest harmonic (a table's sum is the same additions in the same order as a fresh sum,
    /// so this is bit-identical to the tapered path with weight 1).
    fn sum_running(&mut self, target: &Wavetables) -> bool {
        let snapshot_due = self
            .highest
            .get(self.table)
            .is_some_and(|highest| *highest < self.harmonic);
        if snapshot_due {
            if let Some(slot) = table_of(&mut self.scratch, self.table) {
                slot.copy_from_slice(&self.running);
                self.peak = peak_of(slot, self.peak);
            }
            self.table = self.table.saturating_add(1);
            return true;
        }
        if self.harmonic > MAX_HARMONIC {
            self.phase = Phase::Narrow;
            self.table = 0;
            return false;
        }
        let harmonic = self.harmonic;
        self.harmonic = self.harmonic.saturating_add(1);
        let amplitude = self.current_shape().amplitude(harmonic);
        if amplitude == 0.0 {
            return false;
        }
        add_harmonic(&mut self.running, target.sine(), harmonic, amplitude);
        true
    }

    /// A tapered kernel: each table is summed on its own, because its weights depend on its
    /// highest harmonic.
    fn sum_tapered(&mut self, target: &Wavetables) -> bool {
        let Some(highest) = self.highest.get(self.table).copied() else {
            self.phase = Phase::Narrow;
            self.table = 0;
            return false;
        };
        if self.harmonic == 0 {
            if let Some(slot) = table_of(&mut self.scratch, self.table) {
                slot.fill(0.0);
            }
            self.harmonic = 1;
            return true;
        }
        if self.harmonic > highest {
            if let Some(slot) = table_of(&mut self.scratch, self.table) {
                self.peak = peak_of(slot, self.peak);
            }
            self.table = self.table.saturating_add(1);
            self.harmonic = 0;
            return true;
        }
        let harmonic = self.harmonic;
        self.harmonic = self.harmonic.saturating_add(1);
        let amplitude =
            self.current_shape().amplitude(harmonic) * self.kernel.weight(harmonic, highest);
        if amplitude == 0.0 {
            return false;
        }
        if let Some(slot) = table_of(&mut self.scratch, self.table) {
            add_harmonic(slot, target.sine(), harmonic, amplitude);
        }
        true
    }

    /// Scales scratch table `self.table` by one over the shape's peak, over *every* table, not
    /// just the fullest: a short partial sum overshoots more than a long one (Gibbs: 1 + 1/3 of
    /// a square peaks 2 % above the full series), and a table above ±1 would be clipped by the
    /// master clamp, which creates the aliasing the tables avoid. Writes it, with its guard
    /// sample, into `target`.
    fn narrow_table(&self, target: &mut Wavetables) {
        let scale = if self.peak > 0.0 {
            1.0 / self.peak
        } else {
            1.0
        };
        let Some(from) = self.table.checked_mul(TABLE_SIZE) else {
            return;
        };
        let Some(source) = self.scratch.get(from..from.saturating_add(TABLE_SIZE)) else {
            return;
        };
        let start = self
            .shape
            .saturating_mul(TABLE_COUNT)
            .saturating_add(self.table)
            .saturating_mul(STRIDE);
        let Some(out) = target.tables.get_mut(start..start.saturating_add(STRIDE)) else {
            return;
        };
        for (slot, value) in out.iter_mut().zip(source) {
            *slot = narrow(value * scale);
        }
        let guard = out.first().copied().unwrap_or(0.0);
        if let Some(last) = out.get_mut(TABLE_SIZE) {
            *last = guard;
        }
    }
}

/// Table `index` of the scratch area.
fn table_of(scratch: &mut [f64], index: usize) -> Option<&mut [f64]> {
    let from = index.checked_mul(TABLE_SIZE)?;
    scratch.get_mut(from..from.checked_add(TABLE_SIZE)?)
}

/// `sum += amplitude · sin(2π·harmonic·i/N)` for every sample `i`. The base sine at index
/// `(harmonic·i) mod N` is that sine.
fn add_harmonic(sum: &mut [f64], sine: &[f32], harmonic: u16, amplitude: f64) {
    let mut at = 0_usize;
    for slot in sum {
        *slot += amplitude * f64::from(sine.get(at).copied().unwrap_or(0.0));
        at = at.wrapping_add(usize::from(harmonic)) & MASK;
    }
}

/// The larger of `peak` and the largest absolute value in `table`.
fn peak_of(table: &[f64], peak: f64) -> f64 {
    table.iter().fold(peak, |peak, value| peak.max(value.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same_bits(left: &Wavetables, right: &Wavetables) -> bool {
        left.tables.len() == right.tables.len()
            && left
                .tables
                .iter()
                .zip(&right.tables)
                .all(|(a, b)| a.to_bits() == b.to_bits())
    }

    /// One table summed on its own: harmonics `1..=top`, weighted by the kernel.
    fn naive_table(shape: Shape, kernel: Kernel, top: u16, sine: &[f32]) -> Vec<f64> {
        let mut sum = alloc::vec![0.0_f64; TABLE_SIZE];
        for harmonic in 1..=top {
            let amplitude = shape.amplitude(harmonic) * kernel.weight(harmonic, top);
            if amplitude != 0.0 {
                add_harmonic(&mut sum, sine, harmonic, amplitude);
            }
        }
        sum
    }

    /// An independent, naive build: every table summed on its own, in order, then scaled.
    fn reference(kernel: Kernel) -> Wavetables {
        let mut out = Wavetables::empty(kernel);
        let highest = harmonic_ladder();
        for (shape_index, shape) in Shape::ALL.into_iter().enumerate() {
            let tables: Vec<Vec<f64>> = highest
                .iter()
                .map(|top| naive_table(shape, kernel, *top, out.sine()))
                .collect();
            let peak = tables
                .iter()
                .fold(0.0_f64, |peak, table| peak_of(table, peak));
            let scale = if peak > 0.0 { 1.0 / peak } else { 1.0 };
            let first = shape_index
                .saturating_mul(TABLE_COUNT)
                .saturating_mul(STRIDE);
            let narrowed = tables.iter().flat_map(|table| {
                let samples: Vec<f32> = table.iter().map(|value| narrow(value * scale)).collect();
                let guard = samples[0];
                samples.into_iter().chain([guard])
            });
            for (slot, value) in out.tables.iter_mut().skip(first).zip(narrowed) {
                *slot = value;
            }
        }
        out
    }

    /// Builds `kernel` with steps of the given sizes (cycled), checking that no step does more
    /// rows than it was given; whether the result is `expected`.
    fn builds_in_steps(kernel: Kernel, sizes: &[usize], expected: &Wavetables) -> bool {
        let mut built = Wavetables::empty(kernel);
        let mut builder = TableBuilder::new(kernel);
        let mut sizes = sizes.iter().cycle();
        while !builder.is_done() {
            let before = builder.rows();
            let size = *sizes.next().unwrap_or(&1);
            builder.step(&mut built, size);
            let did = builder.rows().saturating_sub(before);
            if usize::try_from(did).map_or(true, |did| did > size) {
                return false;
            }
        }
        same_bits(&built, expected) && built.kernel() == kernel
    }

    #[test]
    fn every_kernel_builds_what_a_naive_table_by_table_sum_builds_bit_for_bit() {
        for kernel in Kernel::ALL {
            assert!(
                same_bits(&Wavetables::new(kernel), &reference(kernel)),
                "{kernel:?}"
            );
        }
    }

    #[test]
    fn a_build_in_any_sequence_of_steps_equals_the_eager_build() {
        let eager: Vec<Wavetables> = Kernel::ALL.into_iter().map(Wavetables::new).collect();
        mt_proptest::check!(
            "table_builder_incremental_equals_eager",
            |source| {
                let sizes: Vec<usize> = (0..source.usize_in(1, 6))
                    .map(|_| source.usize_in(1, 4000))
                    .collect();
                (source.usize_in(0, Kernel::ALL.len() - 1), sizes)
            },
            |(kernel, sizes)| builds_in_steps(Kernel::ALL[*kernel], sizes, &eager[*kernel])
        );
    }

    #[test]
    fn restarting_on_another_kernel_builds_that_kernel() {
        let mut built = Wavetables::empty(Kernel::Fejer);
        let mut builder = TableBuilder::new(Kernel::Fejer);
        builder.step(&mut built, 700);
        assert!(!builder.is_done());
        builder.restart(Kernel::Jackson);
        assert_eq!(builder.rows(), 0);
        builder.finish(&mut built);
        assert!(same_bits(&built, &Wavetables::new(Kernel::Jackson)));
        assert_eq!(built.kernel(), Kernel::Jackson);
        // A finished builder does nothing more.
        assert!(builder.step(&mut built, 10));
    }

    #[test]
    fn a_tapered_build_takes_a_few_thousand_rows() {
        let mut built = Wavetables::empty(Kernel::Fejer);
        let mut builder = TableBuilder::new(Kernel::Fejer);
        builder.finish(&mut built);
        // Sine 28, triangle and square about 1,250 each, saw about 2,500, plus a zeroing, a
        // peak and a scaling row for each of 112 tables.
        assert!(
            (5_000..8_000).contains(&builder.rows()),
            "{}",
            builder.rows()
        );
        let mut dirichlet = TableBuilder::new(Kernel::Dirichlet);
        dirichlet.finish(&mut built);
        assert!(dirichlet.rows() < 2_000, "{}", dirichlet.rows());
    }
}
