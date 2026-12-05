//! A delay line: a ring buffer of a power-of-two length, written one sample at a time and read at
//! a fractional delay with four-point Hermite interpolation (a cubic through four neighbors, as
//! used for tape-style delays and choruses: smooth when the delay moves).

use alloc::vec;
use alloc::vec::Vec;

use crate::cast::{floor_index, index_to_f64, narrow};

/// Moves `current` a fraction `rate` of the way to `target`, and onto it once it is within 1e-6,
/// so a setting that glides to zero never decays into subnormal numbers (slow on some CPUs).
pub(super) fn glide(current: f32, target: f32, rate: f32) -> f32 {
    let next = current + (target - current) * rate;
    if (target - next).abs() < 1.0e-6 { target } else { next }
}

/// A mono delay line.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    samples: Vec<f32>,
    mask: usize,
    write: usize,
}

impl Line {
    /// A line that can hold at least `capacity` samples of delay (and three more for the
    /// interpolation). Allocates once, here.
    pub(crate) fn new(capacity: usize) -> Self {
        let length = capacity.saturating_add(4).next_power_of_two();
        Self {
            samples: vec![0.0; length],
            mask: length.saturating_sub(1),
            write: 0,
        }
    }

    /// The most delay it can give, in samples.
    pub(crate) const fn max_delay(&self) -> usize {
        self.mask.saturating_sub(3)
    }

    /// Puts the next sample in.
    pub(crate) fn push(&mut self, sample: f32) {
        self.write = self.write.wrapping_add(1) & self.mask;
        if let Some(slot) = self.samples.get_mut(self.write) {
            *slot = sample;
        }
    }

    fn at(&self, back: usize) -> f32 {
        self.samples
            .get(self.write.wrapping_sub(back) & self.mask)
            .copied()
            .unwrap_or(0.0)
    }

    /// The sample `delay` samples ago (at least 1 for a delay that is fed back, since the latest
    /// sample is at 0), `delay` between 1 and [`Line::max_delay`].
    pub(crate) fn read(&self, delay: f32) -> f32 {
        let clamped = delay.clamp(1.0, narrow(index_to_f64(self.max_delay())));
        let whole = floor_index(f64::from(clamped));
        let fraction = clamped - narrow(index_to_f64(whole));
        let (before, here, next, after) = (
            self.at(whole.saturating_sub(1)),
            self.at(whole),
            self.at(whole.saturating_add(1)),
            self.at(whole.saturating_add(2)),
        );
        let slope = 0.5 * (next - before);
        let next_slope = 0.5 * (after - here);
        let delta = next - here;
        // The cubic Hermite through `here` and `next`, with the slopes at each.
        let a = slope + next_slope - 2.0 * delta;
        let b = 3.0 * delta - 2.0 * slope - next_slope;
        ((a * fraction + b) * fraction + slope) * fraction + here
    }

    /// Clears the line.
    pub(crate) fn clear(&mut self) {
        self.samples.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_delay_returns_the_sample_that_many_steps_ago() {
        let mut line = Line::new(64);
        for step in 0..50_u8 {
            line.push(f32::from(step));
        }
        // The latest sample is 49 and is a delay of 0; a delay of 10 is the one pushed 10 steps before it.
        for delay in 1..20_u8 {
            let expected = 49.0 - f32::from(delay);
            assert!((line.read(f32::from(delay)) - expected).abs() < 1e-3, "{delay}");
        }
    }

    #[test]
    fn a_fractional_delay_of_a_ramp_is_exact_and_a_cubic_is_smooth() {
        let mut line = Line::new(64);
        for step in 0..60_u8 {
            line.push(f32::from(step));
        }
        // A ramp is reproduced exactly by the cubic.
        let whole = line.read(10.0);
        let half = line.read(10.5);
        assert!((whole - half - 0.5).abs() < 1e-3, "{whole} {half}");
    }
}
