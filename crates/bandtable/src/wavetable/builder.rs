//! Builds the wavetables of one kernel in bounded steps (plans/player.md, P.13).
//!
//! Each table is one inverse FFT of its shape's spectrum, weighted by the kernel
//! (`synthesis.rs`, plans/piano-voice.md, V.4). A [`TableBuilder`] does the work of a kernel as a
//! series of *rows*: one row is one table's transform (with its peak taken), or the scaling of one
//! table into the output. [`TableBuilder::step`] does at most the number of rows it is given, so a
//! host can spread a build over many render calls. The eager build ([`TableBuilder::finish`]) is
//! the same builder run to completion, so the two results are identical bit for bit by
//! construction.
//!
//! The work is done one shape at a time in a preallocated `f64` scratch area, because a shape's
//! tables are all scaled by one over the largest peak among them; then it is scaled and narrowed
//! into the output. Nothing here allocates after [`TableBuilder::new`].

use alloc::vec::Vec;

use super::kernel::Kernel;
use super::synthesis::Synthesis;
use super::tables::{Shape, TABLE_COUNT, TABLE_SIZE, Wavetables, harmonic_ladder};

/// Where a build is within one shape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    /// Nothing done for this shape yet.
    Start,
    /// Transforming each table into the scratch area, one table per row.
    Transform,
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
    synthesis: Synthesis,
    shape: usize,
    phase: Phase,
    /// The table being transformed, or scaled next (by phase).
    table: usize,
    /// The largest absolute sample over the tables of the shape so far.
    peak: f64,
    /// Rows done since [`TableBuilder::restart`], for tests and timing.
    rows: u64,
}

impl TableBuilder {
    /// A builder at the start of `kernel`'s tables. This allocates the scratch area (about
    /// 1 MB) and the transform's; everything after it does not.
    pub(crate) fn new(kernel: Kernel) -> Self {
        Self {
            kernel,
            highest: harmonic_ladder(),
            scratch: alloc::vec![0.0; TABLE_COUNT * TABLE_SIZE],
            synthesis: Synthesis::new(),
            shape: 0,
            phase: Phase::Start,
            table: 0,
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
            target.set_kernel(self.kernel);
        }
        self.is_done()
    }

    fn current_shape(&self) -> Shape {
        Shape::ALL.get(self.shape).copied().unwrap_or(Shape::Sine)
    }

    /// Does the next piece of work. Returns `true` if it cost a row; starting a shape costs none,
    /// so a call that costs no row still makes progress.
    fn advance(&mut self, target: &mut Wavetables) -> bool {
        match self.phase {
            Phase::Start => {
                self.phase = Phase::Transform;
                self.table = 0;
                self.peak = 0.0;
                false
            }
            Phase::Transform => self.transform_table(),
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

    /// One table of the shape: its spectrum, weighted by the kernel for the table's highest
    /// harmonic, through the transform into the scratch area, and its peak taken. A table whose
    /// highest is not known ends the shape's transforms. Returns `true` if it cost a row.
    fn transform_table(&mut self) -> bool {
        let Some(highest) = self.highest.get(self.table).copied() else {
            self.phase = Phase::Narrow;
            self.table = 0;
            return false;
        };
        let shape = self.current_shape();
        if let Some(slot) = table_of(&mut self.scratch, self.table) {
            self.synthesis
                .table(|harmonic| shape.amplitude(harmonic), (self.kernel, highest), slot);
            self.peak = peak_of(slot, self.peak);
        }
        self.table = self.table.saturating_add(1);
        true
    }

    /// Scales scratch table `self.table` by one over the shape's peak, over *every* table, not
    /// just the fullest: a short partial sum overshoots more than a long one (Gibbs: 1 + 1/3 of
    /// a square peaks 2 % above the full series), and a table above ±1 would be clipped by the
    /// master clamp, which creates the aliasing the tables avoid. Writes it, with its guard
    /// sample, into `target`.
    fn narrow_table(&self, target: &mut Wavetables) {
        let scale = if self.peak > 0.0 { 1.0 / self.peak } else { 1.0 };
        let Some(from) = self.table.checked_mul(TABLE_SIZE) else {
            return;
        };
        let Some(source) = self.scratch.get(from..from.saturating_add(TABLE_SIZE)) else {
            return;
        };
        target.write_scaled_table(self.current_shape(), self.table, source, scale);
    }
}

/// Table `index` of the scratch area.
fn table_of(scratch: &mut [f64], index: usize) -> Option<&mut [f64]> {
    let from = index.checked_mul(TABLE_SIZE)?;
    scratch.get_mut(from..from.checked_add(TABLE_SIZE)?)
}

/// The larger of `peak` and the largest absolute value in `table`.
fn peak_of(table: &[f64], peak: f64) -> f64 {
    table.iter().fold(peak, |peak, value| peak.max(value.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `TABLE_SIZE` is a power of two, so `x & MASK` is `x mod TABLE_SIZE`.
    const MASK: usize = TABLE_SIZE - 1;

    /// `sum += amplitude · sin(2π·harmonic·i/N)` for every sample `i`, the way tables were built
    /// before the transform (the base sine at index `(harmonic·i) mod N` is that sine).
    fn add_harmonic(sum: &mut [f64], sine: &[f32], harmonic: u16, amplitude: f64) {
        let mut at = 0_usize;
        for slot in sum {
            *slot += amplitude * f64::from(sine.get(at).copied().unwrap_or(0.0));
            at = at.wrapping_add(usize::from(harmonic)) & MASK;
        }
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
        for shape in Shape::ALL {
            let tables: Vec<Vec<f64>> = highest
                .iter()
                .map(|top| naive_table(shape, kernel, *top, out.sine()))
                .collect();
            let peak = tables.iter().fold(0.0_f64, |peak, table| peak_of(table, peak));
            let scale = if peak > 0.0 { 1.0 / peak } else { 1.0 };
            for (index, table) in tables.iter().enumerate() {
                out.write_scaled_table(shape, index, table, scale);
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
        built.same_samples(expected) && built.kernel() == kernel
    }

    #[test]
    fn every_kernel_builds_what_a_naive_table_by_table_sum_builds_within_a_millionth() {
        for kernel in Kernel::ALL {
            let difference = Wavetables::new(kernel).largest_difference(&reference(kernel));
            assert!(difference < 1.0e-6, "{kernel:?}: {difference}");
        }
    }

    #[test]
    fn a_build_in_any_sequence_of_steps_equals_the_eager_build() {
        let eager: Vec<Wavetables> = Kernel::ALL.into_iter().map(Wavetables::new).collect();
        mt_proptest::check!(
            "table_builder_incremental_equals_eager",
            |source| {
                let sizes: Vec<usize> = (0..source.usize_in(1, 6)).map(|_| source.usize_in(1, 4000)).collect();
                (source.usize_in(0, Kernel::ALL.len() - 1), sizes)
            },
            |(kernel, sizes)| builds_in_steps(Kernel::ALL[*kernel], sizes, &eager[*kernel])
        );
    }

    #[test]
    fn restarting_on_another_kernel_builds_that_kernel() {
        let mut built = Wavetables::empty(Kernel::Fejer);
        let mut builder = TableBuilder::new(Kernel::Fejer);
        builder.step(&mut built, 100);
        assert!(!builder.is_done());
        builder.restart(Kernel::Jackson);
        assert_eq!(builder.rows(), 0);
        builder.finish(&mut built);
        assert!(built.same_samples(&Wavetables::new(Kernel::Jackson)));
        assert_eq!(built.kernel(), Kernel::Jackson);
        // A finished builder does nothing more.
        assert!(builder.step(&mut built, 10));
    }

    #[test]
    fn a_build_takes_a_transform_and_a_scaling_for_each_table_whatever_the_kernel() {
        for kernel in Kernel::ALL {
            let mut built = Wavetables::empty(kernel);
            let mut builder = TableBuilder::new(kernel);
            builder.finish(&mut built);
            // 112 tables (four shapes of 28), each one transform and one scaling.
            assert_eq!(builder.rows(), 224, "{kernel:?}");
        }
    }
}
