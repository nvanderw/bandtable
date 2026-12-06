//! Background wavetable kernel builder and click-free crossfade state machine (plans/player.md,
//! P.13).

use crate::cast::{index_to_f64, narrow, seconds_to_frames};
use crate::oscillator::morphed_sample;
use crate::wavetable::{Fade, Kernel, TableBuilder, TableSet, Wavetables};

/// The most rows of table building a [`super::Synth::render`] call does during a switch of kernel.
///
/// A row is one table's inverse FFT (about 100 µs) or the scaling of one table (about 10 µs), so a
/// call costs at most about 0.4 ms, and a build's 224 rows take 56 calls, about 0.15 s of
/// 128-frame blocks at 48 kHz.
pub const BUILD_ROWS_PER_RENDER: usize = 4;

/// The crossfade from the old tables to the new ones, in seconds.
const FADE_SECONDS: f32 = 0.005;

/// Where a switch of kernel is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Switch {
    /// The tables in use are the requested kernel's, or no build has started yet.
    Idle,
    /// The spare set is being built.
    Building,
    /// The spare set is built and the sound is crossfading to it.
    Fading {
        /// Frames of the fade done.
        frames: usize,
    },
}

/// Owns the active wavetables, spare build buffer, incremental builder, and crossfade progress.
/// Allocates once in [`Self::new`]; all switching and crossfade methods perform zero allocations.
#[derive(Debug)]
pub(super) struct KernelSwitch {
    tables: Wavetables,
    spare: Wavetables,
    builder: TableBuilder,
    requested: Kernel,
    switch: Switch,
    fade_frames: usize,
}

impl KernelSwitch {
    /// Allocates active and spare wavetables plus builder scratch space for `kernel`.
    pub(super) fn new(kernel: Kernel, sample_rate: f32) -> Self {
        Self {
            tables: Wavetables::new(kernel),
            spare: Wavetables::empty(kernel),
            builder: TableBuilder::new(kernel),
            requested: kernel,
            switch: Switch::Idle,
            fade_frames: usize::try_from(seconds_to_frames(f64::from(FADE_SECONDS), f64::from(sample_rate)))
                .unwrap_or(1)
                .max(1),
        }
    }

    /// The summation kernel currently sounding.
    pub(super) const fn active(&self) -> Kernel {
        self.tables.kernel()
    }

    /// The kernel last requested by the host.
    pub(super) const fn requested(&self) -> Kernel {
        self.requested
    }

    /// Records a host request for `kernel`.
    pub(super) const fn request(&mut self, kernel: Kernel) {
        self.requested = kernel;
    }

    /// The active wavetables (for note table selection and previews).
    pub(super) const fn tables(&self) -> &Wavetables {
        &self.tables
    }

    /// Does this render call's bounded share of a kernel build.
    pub(super) fn advance_build(&mut self) {
        if self.switch == Switch::Idle && self.requested != self.tables.kernel() {
            self.builder.restart(self.requested);
            self.switch = Switch::Building;
        }
        if self.switch != Switch::Building {
            return;
        }
        if self.requested == self.tables.kernel() {
            // Asked to go back to the kernel in use: the half-built set is not needed.
            self.switch = Switch::Idle;
            return;
        }
        if self.builder.kernel() != self.requested {
            self.builder.restart(self.requested);
        }
        if self.builder.step(&mut self.spare, BUILD_ROWS_PER_RENDER) {
            self.switch = Switch::Fading { frames: 0 };
        }
    }

    /// Fills `out` with one cycle at `(morph, pulse_width)` from the tables in use, from phase 0.
    pub(super) fn wave_preview(&self, (morph, pulse_width): (f32, f32), out: &mut [f32]) {
        let tables = self.tables();
        let table = tables.table_index_for(1.0, 64.0).unwrap_or(0);
        let count = index_to_f64(out.len().max(1));
        for (step, sample) in (0_u32..).zip(out.iter_mut()) {
            let phase = f64::from(step) / count;
            *sample = morphed_sample(tables, table, (morph, pulse_width), phase);
        }
    }

    /// The table set (and optional crossfade) for the next rendered segment.
    pub(super) fn table_set(&self) -> TableSet<'_> {
        match self.switch {
            Switch::Fading { frames } => {
                let total = narrow(index_to_f64(self.fade_frames));
                TableSet {
                    current: &self.spare,
                    leaving: Some(Fade {
                        from: &self.tables,
                        weight: narrow(index_to_f64(frames)) / total,
                        step: 1.0 / total,
                    }),
                }
            }
            Switch::Idle | Switch::Building => TableSet::from(&self.tables),
        }
    }

    /// Advances the crossfade by `length` rendered frames and swaps tables when complete.
    pub(super) const fn advance_fade(&mut self, length: usize) {
        if let Switch::Fading { frames } = self.switch {
            let done = frames.saturating_add(length);
            if done >= self.fade_frames {
                core::mem::swap(&mut self.tables, &mut self.spare);
                self.switch = Switch::Idle;
            } else {
                self.switch = Switch::Fading { frames: done };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 8_000.0;

    fn step_block(switch: &mut KernelSwitch, frames: usize) {
        switch.advance_build();
        let _tables = switch.table_set();
        switch.advance_fade(frames);
    }

    #[test]
    fn a_switch_is_built_in_bounded_steps_then_equals_the_eager_tables() {
        let mut switch = KernelSwitch::new(Kernel::Dirichlet, RATE);
        step_block(&mut switch, 128);
        switch.request(Kernel::Fejer);
        assert_eq!(switch.active(), Kernel::Dirichlet, "not at once");
        let mut worst = 0;
        let mut blocks = 0;
        while switch.active() != Kernel::Fejer {
            let before = switch.builder.rows();
            step_block(&mut switch, 128);
            let rows = usize::try_from(switch.builder.rows() - before).unwrap();
            worst = worst.max(rows);
            blocks += 1;
            assert!(blocks < 2_000, "never finished");
        }
        assert!(worst <= BUILD_ROWS_PER_RENDER, "{worst} rows in one call");
        assert!((50..=70).contains(&blocks), "{blocks} blocks");
        assert_eq!(switch.switch, Switch::Idle);
        assert!(switch.tables().same_samples(&Wavetables::new(Kernel::Fejer)));
        assert_eq!(switch.tables().kernel(), Kernel::Fejer);
    }

    #[test]
    fn a_request_during_a_build_starts_it_again_and_a_return_cancels_it() {
        let mut switch = KernelSwitch::new(Kernel::Dirichlet, RATE);
        switch.request(Kernel::Fejer);
        for _ in 0..20 {
            step_block(&mut switch, 128);
        }
        assert_eq!(switch.switch, Switch::Building);
        switch.request(Kernel::Jackson);
        step_block(&mut switch, 128);
        assert_eq!(switch.builder.kernel(), Kernel::Jackson);
        assert_eq!(switch.builder.rows(), u64::try_from(BUILD_ROWS_PER_RENDER).unwrap());
        switch.request(Kernel::Dirichlet);
        step_block(&mut switch, 128);
        assert_eq!(switch.switch, Switch::Idle);
        assert_eq!(switch.active(), Kernel::Dirichlet);
        switch.request(Kernel::Jackson);
        for _ in 0..2_000 {
            step_block(&mut switch, 128);
            if switch.active() == Kernel::Jackson {
                break;
            }
        }
        assert_eq!(switch.active(), Kernel::Jackson);
        assert!(switch.tables().same_samples(&Wavetables::new(Kernel::Jackson)));
    }

    #[test]
    fn a_request_during_the_crossfade_is_built_after_it() {
        let mut switch = KernelSwitch::new(Kernel::Dirichlet, RATE);
        switch.request(Kernel::Fejer);
        for _ in 0..2_000 {
            step_block(&mut switch, 8);
            if matches!(switch.switch, Switch::Fading { .. }) {
                break;
            }
        }
        assert!(matches!(switch.switch, Switch::Fading { .. }));
        switch.request(Kernel::Gaussian);
        for _ in 0..2_000 {
            step_block(&mut switch, 128);
            if switch.active() == Kernel::Gaussian {
                break;
            }
        }
        assert_eq!(switch.active(), Kernel::Gaussian);
        assert!(switch.tables().same_samples(&Wavetables::new(Kernel::Gaussian)));
    }
}
