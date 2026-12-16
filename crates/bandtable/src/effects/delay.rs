//! A stereo delay whose time is a note value of the tempo.
//!
//! The delay time is the note value times the seconds per quarter note (the synth is told the
//! tempo by tempo events in its queue), so the echoes follow the music. A new time is reached the
//! way a tape machine reaches one: the read position moves at a bounded rate, bending the pitch of
//! the echoes for a moment, never jumping, so a tempo change never clicks.
//!
//! Each echo returns through a one-pole low-pass (the tone) and the feedback gain, which is below
//! one, so the echoes always die away. With ping-pong each channel feeds the other. It is
//! skipped once its input and its echoes have been silent for longer than its delay.

use super::line::{Line, glide};
use crate::cast::{floor_index, index_to_f64, narrow};

/// The delay memory wanted, in seconds, per channel. The ring buffer is a power of two long, so the
/// delay can reach about 5.5 s at 48 kHz; a longer synced time (a quarter note over 2.7 s) is
/// held at that.
pub(crate) const MAX_SECONDS: f32 = 4.0;

/// The fastest the delay time moves, in samples of delay per sample: 0.2 bends the echoes' pitch by
/// at most about a fifth, and takes a second to move an eighth of a second's worth.
const SLEW: f32 = 0.2;

/// Below this an echo counts as silent.
const SILENT: f32 = 1.0e-7;

/// How far a smoothed setting moves toward its target each sample.
const SMOOTHING: f32 = 0.002;

/// What the delay is told: the settings it reads each sample.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DelaySettings {
    /// The wanted delay, in seconds.
    pub(crate) seconds: f32,
    pub(crate) feedback: f32,
    pub(crate) tone_hz: f32,
    pub(crate) ping_pong: bool,
    pub(crate) level: f32,
}

/// The one-pole low-pass coefficient for a cutoff in hertz.
fn tone_coefficient(tone_hz: f32, sample_rate: f32) -> f32 {
    1.0 - libm::expf(-core::f32::consts::TAU * tone_hz / sample_rate)
}

/// The delay.
#[derive(Clone, Debug)]
pub(crate) struct Delay {
    left: Line,
    right: Line,
    sample_rate: f32,
    /// The delay now, in samples; it moves toward the wanted one by at most [`SLEW`] a sample.
    time: f32,
    feedback: f32,
    tone: f32,
    level: f32,
    filtered: [f32; 2],
    /// Samples for which every echo has been silent.
    quiet: usize,
}

impl Delay {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let capacity = floor_index(f64::from(MAX_SECONDS * sample_rate));
        Self {
            left: Line::new(capacity),
            right: Line::new(capacity),
            sample_rate,
            time: 0.0,
            feedback: 0.0,
            tone: 1.0,
            level: 0.0,
            filtered: [0.0, 0.0],
            quiet: usize::MAX,
        }
    }

    /// Whether the delay has to run for a stretch of `frames`: it is fed, or an echo still sounds.
    pub(crate) fn needed(&self, fed: bool) -> bool {
        // Silent for longer than the delay means no echo is still on its way.
        fed || self.quiet <= floor_index(f64::from(self.time)).saturating_add(4)
    }

    /// Takes every setting at once, with nothing sounding: a delay that was idle starts at its time
    /// and levels, so the first echo is in time and at full level, with nothing gliding.
    pub(crate) fn settle(&mut self, settings: &DelaySettings) {
        self.time = self.clamp(settings.seconds * self.sample_rate);
        self.feedback = settings.feedback.clamp(0.0, 0.95);
        self.level = settings.level;
        self.tone = tone_coefficient(settings.tone_hz, self.sample_rate);
    }

    fn clamp(&self, samples: f32) -> f32 {
        samples.clamp(2.0, narrow(index_to_f64(self.left.max_delay())))
    }

    /// The echoes for one input sample, both channels.
    pub(crate) fn process(&mut self, input: [f32; 2], settings: &DelaySettings) -> [f32; 2] {
        let wanted = self.clamp(settings.seconds * self.sample_rate);
        self.time += (wanted - self.time).clamp(-SLEW, SLEW);
        self.feedback = glide(self.feedback, settings.feedback.clamp(0.0, 0.95), SMOOTHING);
        self.level = glide(self.level, settings.level, SMOOTHING);
        self.tone = glide(self.tone, tone_coefficient(settings.tone_hz, self.sample_rate), SMOOTHING);
        // The echoes: what was put in `time` samples ago (the latest sample is a delay of 0).
        let echo = [self.left.read(self.time - 1.0), self.right.read(self.time - 1.0)];
        for (low, heard) in self.filtered.iter_mut().zip(echo) {
            *low += self.tone * (heard - *low);
        }
        let [low_left, low_right] = self.filtered;
        let [returned_left, returned_right] = if settings.ping_pong {
            [low_right, low_left]
        } else {
            [low_left, low_right]
        };
        self.left.push(input[0] + self.feedback * returned_left);
        self.right.push(input[1] + self.feedback * returned_right);
        let loud = echo[0].abs().max(echo[1].abs());
        self.quiet = if loud < SILENT && input[0].abs().max(input[1].abs()) < SILENT {
            self.quiet.saturating_add(1)
        } else {
            0
        };
        [echo[0] * self.level, echo[1] * self.level]
    }

    /// Empties the delay.
    pub(crate) fn clear(&mut self) {
        self.left.clear();
        self.right.clear();
        self.filtered = [0.0, 0.0];
        self.quiet = usize::MAX;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn settings(seconds: f32, feedback: f32) -> DelaySettings {
        DelaySettings {
            seconds,
            feedback,
            tone_hz: 20_000.0,
            ping_pong: false,
            level: 1.0,
        }
    }

    /// A delay that has settled to its time, level and feedback.
    fn settled(delay_seconds: f32, feedback: f32) -> Delay {
        let mut delay = Delay::new(RATE);
        delay.settle(&settings(delay_seconds, feedback));
        for _ in 0..8000 {
            delay.process([0.0, 0.0], &settings(delay_seconds, feedback));
        }
        delay
    }

    #[test]
    fn a_click_comes_back_after_the_delay_time_within_a_sample() {
        for seconds in [0.1_f32, 0.25, 0.375] {
            let expected = floor_index(f64::from(seconds * RATE));
            let found = loudest_step(seconds, expected + 50);
            assert!(found.abs_diff(expected) <= 1, "{seconds}: echo at {found}, wanted {expected}");
        }
    }

    /// The step, among the first `steps`, at which a click sent into a delay set to `seconds` is loudest.
    fn loudest_step(seconds: f32, steps: usize) -> usize {
        let mut delay = settled(seconds, 0.0);
        let mut at = 0;
        let mut best = 0.0_f32;
        for step in 0..steps {
            let input = if step == 0 { [1.0, 1.0] } else { [0.0, 0.0] };
            let [left, _] = delay.process(input, &settings(seconds, 0.0));
            if left.abs() > best {
                best = left.abs();
                at = step;
            }
        }
        at
    }

    #[test]
    fn with_feedback_below_one_the_echoes_always_die_away() {
        bandtable_proptest::check!(
            "delay_impulse_decays",
            |source| (source.usize_in(0, 950), source.usize_in(5, 40)),
            |&(feedback, milliseconds)| echoes_die_away(feedback, milliseconds)
        );
    }

    /// Whether an impulse into a delay of `milliseconds` with feedback `thousandths / 1000` stays
    /// bounded and ends quieter than it began.
    fn echoes_die_away(thousandths: usize, milliseconds: usize) -> bool {
        let feedback = f32::from(u16::try_from(thousandths).unwrap_or(0)) / 1000.0;
        let seconds = f32::from(u16::try_from(milliseconds).unwrap_or(5)) / 1000.0;
        let mut delay = settled(seconds, feedback);
        let total = 120_000_u32;
        delay.process([1.0, 1.0], &settings(seconds, feedback));
        let (mut early, mut late) = (0.0_f32, 0.0_f32);
        for step in 0..total {
            let [left, right] = delay.process([0.0, 0.0], &settings(seconds, feedback));
            let loud = left.abs().max(right.abs());
            if !loud.is_finite() || loud > 1.0 {
                return false;
            }
            if step < 4000 {
                early = early.max(loud);
            } else if step >= total - 12_000 {
                late = late.max(loud);
            }
        }
        // However slowly it fades, the last tenth is quieter than the start.
        late < early * 0.9
    }

    #[test]
    fn a_new_time_is_reached_by_a_bounded_slide_and_never_a_jump() {
        let mut delay = settled(0.1, 0.0);
        let mut previous = delay.time;
        for _ in 0..70_000 {
            delay.process([0.0, 0.0], &settings(0.35, 0.0));
            // A time of thousands of samples has a rounding step of about 0.002.
            assert!((delay.time - previous).abs() <= SLEW + 0.01);
            previous = delay.time;
        }
        assert!((delay.time - 0.35 * RATE).abs() < 1.0);
    }

    #[test]
    fn a_silent_delay_is_skipped_once_its_echoes_have_died() {
        let mut delay = Delay::new(RATE);
        assert!(!delay.needed(false));
        assert!(delay.needed(true));
        delay.process([1.0, 1.0], &settings(0.1, 0.3));
        assert!(delay.needed(false), "an echo is on its way");
        for _ in 0..200_000 {
            delay.process([0.0, 0.0], &settings(0.1, 0.3));
        }
        assert!(!delay.needed(false));
    }
}
