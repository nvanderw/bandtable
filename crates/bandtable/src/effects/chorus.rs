//! A chorus in the style of the Juno-60's: each channel is delayed by 1.5 to 5 milliseconds, the
//! delay swept by one triangle LFO, in opposite directions on the left and the right, so the two
//! sides detune against each other and the sound widens. The delays are read with four-point
//! Hermite interpolation.
//!
//! It is fed by the patches' chorus sends and returns into the dry mix. It is skipped (and
//! returns nothing) once its input has been silent for longer than its delay, so with every send
//! at zero it costs nothing and changes nothing, bit for bit.

use super::line::{Line, glide};
use crate::cast::{index_to_f64, narrow};

/// The shortest delay, in seconds.
const MIN_DELAY: f32 = 0.0015;
/// The longest delay, in seconds.
const MAX_DELAY: f32 = 0.005;

/// How far a smoothed setting moves toward its target each sample.
const SMOOTHING: f32 = 0.002;

/// The chorus.
#[derive(Clone, Debug)]
pub(crate) struct Chorus {
    left: Line,
    right: Line,
    sample_rate: f32,
    phase: f64,
    depth: f32,
    level: f32,
    /// Samples since the input was last not silent.
    quiet: usize,
}

impl Chorus {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let longest = narrow(index_to_f64(2)) * MAX_DELAY * sample_rate;
        let capacity = crate::cast::floor_index(f64::from(longest));
        Self {
            left: Line::new(capacity),
            right: Line::new(capacity),
            sample_rate,
            phase: 0.0,
            depth: 0.0,
            level: 0.0,
            quiet: usize::MAX,
        }
    }

    /// Whether it is idle: its input has been silent for longer than its delays.
    pub(crate) const fn idle(&self) -> bool {
        self.quiet > self.left.max_delay()
    }

    /// Takes the depth and level at once, while idle, so it starts at full level instead of fading in.
    pub(crate) const fn settle(&mut self, depth: f32, level: f32) {
        self.depth = depth;
        self.level = level;
    }

    /// Whether the chorus has to run for a stretch of `frames`: its input is not silent, or its
    /// delays have not yet emptied. Moves the silence counter on.
    pub(crate) const fn needed(&mut self, fed: bool, frames: usize) -> bool {
        self.quiet = if fed { 0 } else { self.quiet.saturating_add(frames) };
        self.quiet <= self.left.max_delay()
    }

    /// The wet signal for one input sample, both channels: the delayed, swept copies times the
    /// level. `rate_hz`, `depth` and `level` are the settings; the last two glide.
    pub(crate) fn process(&mut self, input: [f32; 2], (rate_hz, depth, level): (f32, f32, f32)) -> [f32; 2] {
        self.depth = glide(self.depth, depth, SMOOTHING);
        self.level = glide(self.level, level, SMOOTHING);
        self.phase += f64::from(rate_hz) / f64::from(self.sample_rate);
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let sweep = triangle(self.phase);
        let middle = f32::midpoint(MIN_DELAY, MAX_DELAY);
        let reach = 0.5 * (MAX_DELAY - MIN_DELAY) * self.depth;
        let delay_left = (middle + reach * sweep) * self.sample_rate;
        let delay_right = (middle - reach * sweep) * self.sample_rate;
        self.left.push(input[0]);
        self.right.push(input[1]);
        [
            self.left.read(delay_left) * self.level,
            self.right.read(delay_right) * self.level,
        ]
    }

    /// Empties the delays.
    pub(crate) fn clear(&mut self) {
        self.left.clear();
        self.right.clear();
        self.quiet = usize::MAX;
    }
}

/// A triangle from −1 to 1 over a cycle, starting at 0 and rising.
fn triangle(phase: f64) -> f32 {
    let value = if phase < 0.25 {
        4.0 * phase
    } else if phase < 0.75 {
        2.0 - 4.0 * phase
    } else {
        4.0 * phase - 4.0
    };
    narrow(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn a_silent_chorus_stays_silent_and_is_skipped_after_its_delay() {
        let mut chorus = Chorus::new(RATE);
        assert!(!chorus.needed(false, 128), "never fed: not needed");
        assert!(chorus.needed(true, 128));
        // Its delays hold the input for at most their length.
        assert!(chorus.needed(false, 100));
        assert!(!chorus.needed(false, 2000));
        for _ in 0..1000 {
            assert_eq!(chorus.process([0.0, 0.0], (1.0, 0.5, 0.5)), [0.0, 0.0]);
        }
    }

    #[test]
    fn the_two_channels_are_swept_in_opposite_directions() {
        let mut chorus = Chorus::new(RATE);
        // A steady tone through it: the sides differ once the sweep has moved.
        let mut widest = 0.0_f32;
        for step in 0..48_000_u32 {
            let phase = f64::from(step) * 440.0 / f64::from(RATE);
            let sample = narrow((phase * core::f64::consts::TAU).sin());
            let [left, right] = chorus.process([sample, sample], (2.0, 1.0, 1.0));
            if step > 24_000 {
                widest = widest.max((left - right).abs());
            }
        }
        assert!(widest > 0.1, "{widest}");
    }

    #[test]
    fn the_output_is_bounded_by_the_input_times_the_level() {
        bandtable_proptest::check!(
            "chorus_bounded",
            |source| (source.usize_in(1, 800), source.usize_in(0, 1000), source.usize_in(0, 1000)),
            |&(rate, depth, level)| stays_bounded(rate, depth, level)
        );
    }

    /// Runs a square-ish wave through a chorus set from hundredths of hertz and thousandths.
    fn stays_bounded(rate: usize, depth: usize, level: usize) -> bool {
        let thousandths = |value: usize| f32::from(u16::try_from(value).unwrap_or(0)) / 1000.0;
        let settings = (thousandths(rate) * 10.0, thousandths(depth), thousandths(level));
        let mut chorus = Chorus::new(RATE);
        (0..5000_u32).all(|step| {
            let sample = if step.rem_euclid(7) < 3 { 1.0 } else { -1.0 };
            let [left, right] = chorus.process([sample, -sample], settings);
            left.abs() <= 1.3 && right.abs() <= 1.3
        })
    }
}
