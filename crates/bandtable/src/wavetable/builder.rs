//! Builds the wavetables of one kernel in bounded steps (plans/archive/player.md, P.13).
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
//! tables are all scaled by one over the largest peak among them; each is narrowed into the output
//! with the gain that brings it to the sine's loudness (`leveling.rs`). Nothing here allocates after
//! [`TableBuilder::new`].

use alloc::vec::Vec;

use super::families::WaveFamily;
use super::kernel::Kernel;
use super::leveling::{reference_notes_hz, table_gain};
use super::synthesis::Synthesis;
#[cfg(test)]
use super::tables::Shape;
use super::tables::{MAX_HARMONIC, TABLE_COUNT, TABLE_SIZE, Wavetables, harmonic_ladder};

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
    /// The note each table is leveled at.
    notes: [f64; TABLE_COUNT],
    /// One shape's tables as `f64`, before scaling: `TABLE_COUNT × TABLE_SIZE`.
    scratch: Vec<f64>,
    /// The frame's coefficient of each harmonic, `0..=MAX_HARMONIC`: taken once, by its first table's
    /// transform, for the frame's 28 transforms and the leveling of each (a sync frame's cost a sine and a
    /// cosine for each piece of the cycle).
    coefficients: Vec<(f64, f64)>,
    synthesis: Synthesis,
    /// Which on-demand families to build, after the classic shapes (which are always built).
    wanted: [bool; 3],
    /// The frame being built, counted over the classic shapes and then the wanted families.
    job: usize,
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
            notes: reference_notes_hz(&harmonic_ladder()),
            scratch: alloc::vec![0.0; TABLE_COUNT * TABLE_SIZE],
            coefficients: alloc::vec![(0.0, 0.0); usize::from(MAX_HARMONIC) + 1],
            synthesis: Synthesis::new(),
            wanted: [false; 3],
            job: 0,
            phase: Phase::Start,
            table: 0,
            peak: 0.0,
            rows: 0,
        }
    }

    /// Starts over on `kernel`, building the families `wanted` too. Allocates nothing.
    pub(crate) const fn restart(&mut self, kernel: Kernel, wanted: [bool; 3]) {
        self.kernel = kernel;
        self.wanted = wanted;
        self.job = 0;
        self.phase = Phase::Start;
        self.table = 0;
        self.peak = 0.0;
        self.rows = 0;
    }

    /// The kernel being built.
    pub(crate) const fn kernel(&self) -> Kernel {
        self.kernel
    }

    /// The on-demand families being built with the classic shapes.
    pub(crate) const fn wanted(&self) -> [bool; 3] {
        self.wanted
    }

    /// Rows done since the build began.
    #[cfg(test)]
    pub(crate) const fn rows(&self) -> u64 {
        self.rows
    }

    /// Whether every table has been written.
    pub(crate) fn is_done(&self) -> bool {
        self.current().is_none()
    }

    /// Runs the build to the end.
    pub(crate) fn finish(&mut self, target: &mut Wavetables) {
        while !self.step(target, usize::MAX) {}
    }

    /// Does at most `rows` rows of work into `target`. Returns `true` once every table is
    /// written (and then stamps `target` with the kernel); further calls do nothing.
    pub(crate) fn step(&mut self, target: &mut Wavetables, rows: usize) -> bool {
        self.step_from(target, None, rows)
    }

    /// As [`Self::step`], but a frame that `source`, a finished set, holds built with the same kernel
    /// is copied from it in one row instead of being built: when a family is added to the tables in
    /// use, only the new family is built. The copy is what a build would write, bit for bit, because a
    /// frame's build depends only on the kernel and the frame.
    pub(crate) fn step_from(&mut self, target: &mut Wavetables, source: Option<&Wavetables>, rows: usize) -> bool {
        let source = source.filter(|source| source.kernel() == self.kernel);
        let mut left = rows;
        while left > 0 && !self.is_done() {
            if self.copied(target, source) || self.advance(target) {
                left = left.saturating_sub(1);
                self.rows = self.rows.saturating_add(1);
            }
        }
        if self.is_done() {
            target.set_kernel(self.kernel);
            for (family, wanted) in WaveFamily::EXTRA.into_iter().zip(self.wanted) {
                target.set_built(family, wanted);
            }
        }
        self.is_done()
    }

    /// The frame being built: the family and the frame in it, or `None` when every one is done.
    /// The classic shapes come first, then each wanted family in turn.
    fn current(&self) -> Option<(WaveFamily, usize)> {
        let mut left = self.job;
        let wanted = WaveFamily::EXTRA.into_iter().zip(self.wanted).filter(|(_, wanted)| *wanted);
        for family in core::iter::once(WaveFamily::Classic).chain(wanted.map(|(family, _)| family)) {
            if left < family.frames() {
                return Some((family, left));
            }
            left = left.saturating_sub(family.frames());
        }
        None
    }

    /// At the start of a frame that `source` holds built, copies it whole into `target` and moves to
    /// the next. Returns `true` if it did (a row).
    fn copied(&mut self, target: &mut Wavetables, source: Option<&Wavetables>) -> bool {
        let (Phase::Start, Some(source), Some(at)) = (self.phase, source, self.current()) else {
            return false;
        };
        if !source.is_built(at.0) || !target.copy_frame(source, at) {
            return false;
        }
        self.job = self.job.saturating_add(1);
        true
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
                    self.job = self.job.saturating_add(1);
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
        let Some((family, frame)) = self.current() else {
            return false;
        };
        if self.table == 0 {
            for (harmonic, slot) in (1..).zip(self.coefficients.iter_mut().skip(1)) {
                *slot = family.coefficient(frame, harmonic);
            }
        }
        if let Some(slot) = table_of(&mut self.scratch, self.table) {
            let coefficients = &self.coefficients;
            let coefficient = |harmonic: u16| coefficients.get(usize::from(harmonic)).copied().unwrap_or((0.0, 0.0));
            self.synthesis.table(coefficient, (self.kernel, highest), slot);
            self.peak = peak_of(slot, self.peak);
        }
        self.table = self.table.saturating_add(1);
        true
    }

    /// Scales scratch table `self.table` and writes it, with its guard sample, into `target`. First
    /// by one over the shape's peak over *every* table, not just the fullest: a short partial sum
    /// overshoots more than a long one (Gibbs: 1 + 1/3 of a square peaks 2 % above the full series).
    /// Its gain is the one that gives it the loudness of the sine at the notes it serves
    /// (`leveling.rs`), never taking it above ±1: a louder table would be clipped by the limiter's
    /// ceiling, which creates the aliasing the tables avoid. A table that holds only rounding (a sync
    /// frame whose harmonics all lie past it) has a gain of 1, and stays silent.
    fn narrow_table(&self, target: &mut Wavetables) {
        let shape_scale = if self.peak > 0.0 { 1.0 / self.peak } else { 1.0 };
        let Some(from) = self.table.checked_mul(TABLE_SIZE) else {
            return;
        };
        let Some(source) = self.scratch.get(from..from.saturating_add(TABLE_SIZE)) else {
            return;
        };
        let (Some(at), Some(highest), Some(note)) = (
            self.current(),
            self.highest.get(self.table).copied(),
            self.notes.get(self.table).copied(),
        ) else {
            return;
        };
        let power = |harmonic: u16| {
            let (sine, cosine) = self.coefficients.get(usize::from(harmonic)).copied().unwrap_or((0.0, 0.0));
            let weight = self.kernel.weight(harmonic, highest) * shape_scale;
            (sine * sine + cosine * cosine) * weight * weight / 2.0
        };
        let gain = table_gain(power, (highest, note), peak_of(source, 0.0) * shape_scale);
        target.write_scaled_table(at, self.table, source, (shape_scale, gain));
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
    use super::super::families::{sync_coefficient, sync_ratio};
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

    /// An independent, naive build: every table summed on its own, in order, then scaled by the
    /// shape's peak, with the gain that brings it to the sine's loudness.
    fn reference(kernel: Kernel) -> Wavetables {
        let mut out = Wavetables::empty(kernel);
        let highest = harmonic_ladder();
        let notes = reference_notes_hz(&highest);
        for shape in Shape::ALL {
            let tables: Vec<Vec<f64>> = highest
                .iter()
                .map(|top| naive_table(shape, kernel, *top, out.sine()))
                .collect();
            let peak = tables.iter().fold(0.0_f64, |peak, table| peak_of(table, peak));
            let scale = if peak > 0.0 { 1.0 / peak } else { 1.0 };
            for ((index, table), (top, note)) in tables.iter().enumerate().zip(highest.into_iter().zip(notes)) {
                let power = |h: u16| (shape.amplitude(h) * kernel.weight(h, top) * scale).powi(2) / 2.0;
                let gain = table_gain(power, (top, note), peak_of(table, 0.0) * scale);
                out.write_scaled_table((WaveFamily::Classic, shape.position()), index, table, (scale, gain));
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
        bandtable_proptest::check!(
            "table_builder_incremental_equals_eager",
            |source| {
                let sizes: Vec<usize> = source.vec_of(1, 6, |inner| inner.usize_in(1, 4000));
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
        builder.restart(Kernel::Jackson, [false; 3]);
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

    /// Every set of tables of `kernel` with all three on-demand families built.
    fn with_families(kernel: Kernel) -> Wavetables {
        let mut built = Wavetables::empty(kernel);
        for family in WaveFamily::EXTRA {
            built.allocate(family);
        }
        let mut builder = TableBuilder::new(kernel);
        builder.restart(kernel, [true; 3]);
        builder.finish(&mut built);
        built
    }

    #[test]
    fn a_family_is_built_with_the_classic_shapes_and_leaves_them_as_they_were() {
        let plain = Wavetables::new(Kernel::Fejer);
        let built = with_families(Kernel::Fejer);
        assert!(plain.same_samples(&built), "the classic tables are untouched");
        for family in WaveFamily::EXTRA {
            assert!(!plain.is_built(family) && built.is_built(family), "{family:?}");
        }
        // 4 + 15 + 8 + 8 frames of 28 tables, each a transform and a scaling.
        let mut counted = TableBuilder::new(Kernel::Fejer);
        counted.restart(Kernel::Fejer, [true; 3]);
        counted.finish(&mut Wavetables::empty(Kernel::Fejer));
        assert_eq!(counted.rows(), 2 * 28 * 35);
    }

    #[test]
    fn every_table_of_every_family_holds_nothing_above_its_highest_harmonic_under_every_kernel() {
        let mut synthesis = Synthesis::new();
        // The two kernels at the ends of the taper: no taper, and the widest.
        for kernel in [Kernel::Dirichlet, Kernel::Gaussian] {
            let built = with_families(kernel);
            for family in WaveFamily::EXTRA {
                let above = content_above_the_highest(&built, &mut synthesis, family);
                assert!(above < 1.0e-5, "{kernel:?} {family:?}: {above}");
            }
        }
    }

    /// The largest harmonic above its table's highest, over every frame and table of a family.
    fn content_above_the_highest(built: &Wavetables, synthesis: &mut Synthesis, family: WaveFamily) -> f64 {
        let mut worst = 0.0_f64;
        for (frame, (index, highest)) in
            (0..family.frames()).flat_map(|f| harmonic_ladder().into_iter().enumerate().map(move |t| (f, t)))
        {
            let table = built.frame_table(family, frame, index);
            assert_eq!(table.len(), TABLE_SIZE + 1);
            let magnitudes = synthesis.magnitudes(table);
            let above = magnitudes
                .iter()
                .skip(usize::from(highest) + 1)
                .fold(0.0_f64, |a, b| a.max(*b));
            worst = worst.max(above);
        }
        worst
    }

    /// The gain the loudness rule gave a built table, below its ceiling (without the bass floor).
    fn gain_of(built: &Wavetables, (family, frame, index): (WaveFamily, usize, usize)) -> f32 {
        built.levels().stored((family, frame), index)
    }

    #[test]
    fn at_any_pitch_and_rate_the_table_read_with_its_gain_stays_within_one() {
        let built = with_families(Kernel::Dirichlet);
        let peaks: Vec<Vec<Vec<f32>>> = WaveFamily::ALL
            .into_iter()
            .map(|family| {
                (0..family.frames())
                    .map(|frame| peaks_of_frame(&built, (family, frame)))
                    .collect()
            })
            .collect();
        bandtable_proptest::check!(
            "leveled_read_within_one",
            |source| {
                let family = source.usize_in(0, WaveFamily::ALL.len() - 1);
                let frame = source.usize_in(0, WaveFamily::ALL[family].frames() - 1);
                let rate = [44_100.0_f32, 48_000.0, 96_000.0][source.usize_in(0, 2)];
                (
                    family,
                    frame,
                    rate,
                    f32::from(u16::try_from(source.usize_in(20, 20_000)).unwrap()),
                )
            },
            |&(family, frame, rate, hz)| {
                let index = built.table_index_for(hz, rate).unwrap();
                let levels = built.levels();
                let gain = levels.gain((WaveFamily::ALL[family], frame), levels.level_at(hz), index);
                gain * peaks[family][frame][index] <= 1.0 + 1.0e-6
            }
        );
    }

    /// The gain, dB, that would give a built table, read with its gain, the sine's loudness at the
    /// notes it serves, and its peak so read; `None` for a table of only rounding.
    fn gain_still_wanted(
        built: &Wavetables,
        synthesis: &mut Synthesis,
        (family, frame, index): (WaveFamily, usize, usize),
    ) -> Option<(f64, f32)> {
        let table = built.frame_table(family, frame, index);
        let magnitudes = synthesis.magnitudes(table);
        if magnitudes.iter().all(|magnitude| *magnitude < 1.0e-6) {
            return None;
        }
        let read_gain = gain_of(built, (family, frame, index));
        // Below 1e-6 a harmonic is the rounding of the f32 samples, not part of the table.
        let power = |h: u16| {
            let magnitude = magnitudes[usize::from(h)];
            if magnitude < 1.0e-6 {
                0.0
            } else {
                (magnitude * f64::from(read_gain)).powi(2) / 2.0
            }
        };
        let note = reference_notes_hz(&harmonic_ladder())[index];
        let gain = table_gain(power, (harmonic_ladder()[index], note), 0.0);
        let peak = table.iter().fold(0.0_f32, |p, s| p.max(s.abs())) * read_gain;
        Some((20.0 * libm::log10(gain), peak))
    }

    /// Whether a table that still wants `gain` dB, with this `peak`, is leveled: at the sine's loudness,
    /// or short of it only because it is at its ceiling of one.
    fn is_leveled((gain, peak): (f64, f32)) -> bool {
        peak <= 1.0 + 1.0e-6 && (gain.abs() < 0.05 || (gain > 0.0 && peak > 1.0 - 1.0e-4))
    }

    #[test]
    fn every_table_has_the_sine_s_loudness_unless_that_would_take_it_above_one() {
        let ladder = harmonic_ladder();
        let mut synthesis = Synthesis::new();
        let tables = WaveFamily::ALL.into_iter().flat_map(|family| {
            (0..family.frames()).flat_map(move |frame| (0..TABLE_COUNT).map(move |index| (family, frame, index)))
        });
        // A rung shared with the next table is never played.
        let played: Vec<_> = tables
            .filter(|(_, _, index)| ladder.get(index.saturating_add(1)) != ladder.get(*index))
            .collect();
        for kernel in [Kernel::Dirichlet, Kernel::Gaussian] {
            let built = with_families(kernel);
            for at in played.iter().copied() {
                let wanted = gain_still_wanted(&built, &mut synthesis, at);
                assert!(wanted.is_none_or(is_leveled), "{kernel:?} {at:?}: {wanted:?} (dB, peak)");
            }
        }
    }

    #[test]
    fn the_master_gain_makes_up_the_saw_s_cut_at_middle_c() {
        // The saw's gain as a note of middle C reads it.
        let tables = Wavetables::new(Kernel::Dirichlet);
        let levels = tables.levels();
        let read = tables.table_index_for(261.63, 48_000.0).unwrap();
        let gain = levels.gain((WaveFamily::Classic, Shape::Saw.position()), levels.level_at(261.63), read);
        let cut_db = 20.0 * libm::log10(f64::from(gain));
        assert!(
            (cut_db + super::super::leveling::WAVETABLE_MAKE_UP_DB).abs() < 0.05,
            "{cut_db}"
        );
    }

    /// The peak of each of a frame's tables.
    fn peaks_of_frame(built: &Wavetables, (family, frame): (WaveFamily, usize)) -> Vec<f32> {
        (0..TABLE_COUNT)
            .map(|index| {
                built
                    .frame_table(family, frame, index)
                    .iter()
                    .fold(0.0_f32, |p, s| p.max(s.abs()))
            })
            .collect()
    }

    #[test]
    fn every_frame_peaks_at_one_over_its_tables_and_none_goes_above() {
        let built = with_families(Kernel::Dirichlet);
        for family in WaveFamily::EXTRA {
            for frame in 0..family.frames() {
                let peaks = peaks_of_frame(&built, (family, frame));
                let loudest = peaks.iter().fold(0.0_f32, |a, b| a.max(*b));
                assert!((loudest - 1.0).abs() < 1e-5, "{family:?} frame {frame}: {loudest}");
                assert!(
                    peaks.iter().all(|peak| *peak <= 1.0 + 1e-6),
                    "{family:?} frame {frame}: {peaks:?}"
                );
            }
        }
    }

    #[test]
    fn crossfading_two_sync_frames_stays_near_the_table_of_the_ratio_between_them() {
        // The exact table at the middle ratio of frames `frame` and `frame + 1`, against the mean of
        // those two, for the fullest table, normalized by its own peak.
        let built = with_families(Kernel::Dirichlet);
        let mut synthesis = Synthesis::new();
        let highest = *harmonic_ladder().last().unwrap();
        let mut worst = 0.0_f64;
        for frame in 0..WaveFamily::Sync.frames() - 1 {
            let middle = f64::midpoint(sync_ratio(frame), sync_ratio(frame + 1));
            let mut exact = alloc::vec![0.0; TABLE_SIZE];
            synthesis.table(|h| sync_coefficient(middle, h), (Kernel::Dirichlet, highest), &mut exact);
            let peak = exact.iter().fold(0.0_f64, |a, b| a.max(b.abs()));
            let (low, high) = (
                built.frame_table(WaveFamily::Sync, frame, TABLE_COUNT - 1),
                built.frame_table(WaveFamily::Sync, frame + 1, TABLE_COUNT - 1),
            );
            // The built tables are scaled to a peak of one each, so scale them back by the peaks.
            let mut scaled = |table: &[f32], ratio: f64| {
                let mut raw = alloc::vec![0.0; TABLE_SIZE];
                synthesis.table(|h| sync_coefficient(ratio, h), (Kernel::Dirichlet, highest), &mut raw);
                let own = raw.iter().fold(0.0_f64, |a, b| a.max(b.abs()));
                table
                    .iter()
                    .take(TABLE_SIZE)
                    .map(|s| f64::from(*s) * own)
                    .collect::<Vec<f64>>()
            };
            let (a, b) = (scaled(low, sync_ratio(frame)), scaled(high, sync_ratio(frame + 1)));
            let difference = a
                .iter()
                .zip(&b)
                .zip(&exact)
                .map(|((a, b), exact)| (f64::midpoint(*a, *b) - exact).abs())
                .fold(0.0_f64, f64::max);
            worst = worst.max(difference / peak);
        }
        assert!(worst < SYNC_CROSSFADE_TOLERANCE, "{worst}");
    }

    /// How far, as a share of the table's peak, the mean of two neighboring sync frames may be from
    /// the exact table between them (plans/archive/synth-sounds.md, S.6). Measured at 1.02 with the frames
    /// half a ratio apart: a hard-synced saw changes its shape fast with the ratio, so the crossfade
    /// is a blend of two sync sounds, not the sound between them. Closing it to a quarter of the
    /// peak would take frames about 0.1 apart (71 of them, 32 MB).
    const SYNC_CROSSFADE_TOLERANCE: f64 = 1.1;
}
