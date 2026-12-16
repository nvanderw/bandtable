//! A look-ahead peak limiter: when the mix would go past a threshold, it turns the whole mix down
//! smoothly instead of reshaping the wave.
//!
//! **Why not a clamp or a soft-clipping curve.** Both bend each loud peak, which adds harmonics
//! and intermodulation products that were not in the music. A dense organ texture (the BWV 535
//! fugue with four ranks per line, about 3× full scale) bends a tenth of its samples, and that
//! is heard as crackle and static. Riding the gain changes only the level, and slowly compared
//! with the waveform, so the music keeps its shape.
//!
//! **Stereo, linked.** One gain is computed from the louder channel, `x = max(|L|, |R|)`, and
//! applied to both, so a loud passage on one side cannot pull the image toward the other
//! (plans/archive/player.md, P.6).
//!
//! **How, for each frame `x`:**
//! 1. The gain this frame needs: `min(1, THRESHOLD / x)`.
//! 2. Release: the running gain drops to that at once, and rises back toward it with a one-pole
//!    smoother of time constant [`RELEASE_SECONDS`]. So it never exceeds the gain needed.
//! 3. Hold: the minimum of the running gain over the last `L` samples ([`LOOKAHEAD_SECONDS`]).
//! 4. Attack: the mean of the held gain over the last `L` samples, a ramp over `L` samples
//!    rather than a step.
//! 5. The output is the input from `L − 1` samples ago, times that mean.
//!
//! Every held value averaged in step 4 covers the delayed sample of step 5, so the mean is at
//! most the gain that sample needs: the output never exceeds the threshold, up to rounding. A
//! signal that never reaches the threshold comes out exactly as it went in, `L − 1` samples
//! later. This is the hold-then-average construction of Geraint Luff, "Designing a
//! straightforward limiter" (Signalsmith Audio, 2022).
//!
//! Nothing here allocates after [`Limiter::new`].

use alloc::vec;
use alloc::vec::Vec;

use crate::cast::{index_to_f64, narrow, seconds_to_frames};

/// The highest level the limiter lets through. Below 1 so that rounding never reaches full scale.
pub(crate) const THRESHOLD: f32 = 0.9;
/// How far ahead the limiter looks, which is also how long its attack ramp is.
pub(crate) const LOOKAHEAD_SECONDS: f64 = 0.002;
/// How quickly the gain recovers after a loud passage.
pub(crate) const RELEASE_SECONDS: f32 = 0.15;

/// The limiter's state. Its buffers are sized once, for one sample rate.
#[derive(Clone, Debug)]
pub(crate) struct Limiter {
    /// The per-sample fraction of the way the running gain rises toward the gain needed.
    release_step: f32,
    /// The running gain of step 2.
    gain: f32,
    /// The running gain of the last `L` samples (step 3).
    recent_gains: Vec<f32>,
    /// The held gain of the last `L` samples (step 4).
    held_gains: Vec<f32>,
    /// The sum of `held_gains`, kept in `f64` so that adding and removing does not drift.
    held_sum: f64,
    /// Where the next gain goes in `recent_gains` and `held_gains`.
    gain_position: usize,
    /// The input of the last `L − 1` frames, both channels (step 5).
    delayed: Vec<[f32; 2]>,
    /// Where the next input goes in `delayed`; the sample there is the one to output.
    delay_position: usize,
}

impl Limiter {
    /// A limiter at rest (gain 1, silent delay line). This allocates.
    pub(crate) fn new(sample_rate: f32) -> Self {
        let frames = seconds_to_frames(LOOKAHEAD_SECONDS, f64::from(sample_rate));
        // At least two, so that the delay line has a sample in it.
        let length = usize::try_from(frames).unwrap_or(usize::MAX).clamp(2, 65_536);
        Self {
            release_step: (1.0 / (RELEASE_SECONDS * sample_rate)).clamp(0.0, 1.0),
            gain: 1.0,
            recent_gains: vec![1.0; length],
            held_gains: vec![1.0; length],
            held_sum: index_to_f64(length),
            gain_position: 0,
            delayed: vec![[0.0; 2]; length.saturating_sub(1)],
            delay_position: 0,
        }
    }

    /// How many samples the output lags the input.
    #[cfg(test)]
    pub(crate) const fn latency(&self) -> usize {
        self.delayed.len()
    }

    /// Back to rest: the delay line is silenced and the gain is 1 (the stop button).
    pub(crate) fn reset(&mut self) {
        self.gain = 1.0;
        self.recent_gains.fill(1.0);
        self.held_gains.fill(1.0);
        self.held_sum = index_to_f64(self.held_gains.len());
        self.gain_position = 0;
        self.delayed.fill([0.0; 2]);
        self.delay_position = 0;
    }

    /// Takes the next input frame (left, right) and returns the next output frame.
    pub(crate) fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let [left, right] = input;
        let magnitude = left.abs().max(right.abs());
        let needed = if magnitude > THRESHOLD { THRESHOLD / magnitude } else { 1.0 };
        self.gain = if needed < self.gain {
            needed
        } else {
            self.gain + (needed - self.gain) * self.release_step
        };
        if let Some(slot) = self.recent_gains.get_mut(self.gain_position) {
            *slot = self.gain;
        }
        let held = self.recent_gains.iter().copied().fold(1.0_f32, f32::min);
        if let Some(slot) = self.held_gains.get_mut(self.gain_position) {
            let outgoing = core::mem::replace(slot, held);
            self.held_sum += f64::from(held) - f64::from(outgoing);
        }
        self.gain_position = next_position(self.gain_position, self.held_gains.len());
        let mean = narrow(self.held_sum / index_to_f64(self.held_gains.len())).min(1.0);
        let [out_left, out_right] = self
            .delayed
            .get_mut(self.delay_position)
            .map_or(input, |slot| core::mem::replace(slot, input));
        self.delay_position = next_position(self.delay_position, self.delayed.len());
        [(out_left * mean).clamp(-1.0, 1.0), (out_right * mean).clamp(-1.0, 1.0)]
    }
}

/// The next index of a ring buffer of `length`.
const fn next_position(position: usize, length: usize) -> usize {
    let next = position.wrapping_add(1);
    if next >= length { 0 } else { next }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    const RATE: f32 = 8000.0;

    /// The same signal in both channels; returns the left output.
    fn run(limiter: &mut Limiter, input: &[f32]) -> Vec<f32> {
        input.iter().map(|&sample| limiter.process([sample, sample])[0]).collect()
    }

    fn run_stereo(limiter: &mut Limiter, input: &[[f32; 2]]) -> Vec<[f32; 2]> {
        input.iter().map(|&frame| limiter.process(frame)).collect()
    }

    /// A sample from small integers, in hundredths, up to ±`limit`.
    fn sample(source: &mut bandtable_proptest::Source, limit: i32) -> f32 {
        f32::from(i16::try_from(source.i32_in(limit.saturating_neg(), limit)).unwrap_or(0)) / 100.0
    }

    /// Two independent channels, up to ±`limit` hundredths.
    fn stereo(source: &mut bandtable_proptest::Source, limit: i32) -> Vec<[f32; 2]> {
        source.vec_of(0, 400, |s| [sample(s, limit), sample(s, limit)])
    }

    /// A sample's size, with a non-finite sample as infinite, so that `f32::max` cannot drop a NaN.
    fn magnitude(sample: f32) -> f32 {
        if sample.is_finite() { sample.abs() } else { f32::INFINITY }
    }

    /// The search climbs the peak toward the threshold (plans/property-search.md, G.4).
    #[test]
    fn neither_channel_ever_exceeds_the_threshold() {
        bandtable_proptest::check!("synth_limiter_bounded_stereo", |source| stereo(source, 30_000), |input| {
            let mut limiter = Limiter::new(RATE);
            let peak = run_stereo(&mut limiter, input)
                .iter()
                .flatten()
                .fold(0.0_f32, |peak, sample| peak.max(magnitude(*sample)));
            bandtable_proptest::Scored {
                score: f64::from(peak),
                verdict: peak <= THRESHOLD + 1e-5,
            }
        });
    }

    #[test]
    fn a_signal_below_the_threshold_comes_out_unchanged_only_later() {
        bandtable_proptest::check!("synth_limiter_transparent_stereo", |source| stereo(source, 90), |input| {
            let mut limiter = Limiter::new(RATE);
            let latency = limiter.latency();
            let output = run_stereo(&mut limiter, input);
            let silent_start = output.iter().take(latency).flatten().all(|s| *s == 0.0);
            let delayed = output
                .iter()
                .skip(latency)
                .zip(input)
                .all(|(out, inp)| out[0].to_bits() == inp[0].to_bits() && out[1].to_bits() == inp[1].to_bits());
            silent_start && delayed
        });
    }

    #[test]
    fn the_channels_are_linked_so_a_loud_left_turns_the_right_down_equally() {
        let mut limiter = Limiter::new(RATE);
        let latency = limiter.latency();
        let mut input = vec![[0.5_f32, 0.25]; 800];
        input.extend(vec![[3.0_f32, 0.25]; 800]);
        let output = run_stereo(&mut limiter, &input);
        let [left, right] = output[1200 + latency];
        assert!((left - THRESHOLD).abs() < 1e-4);
        // The same gain, THRESHOLD / 3, on the quiet right channel.
        assert!((right - 0.25 * THRESHOLD / 3.0).abs() < 1e-4, "{right}");
        // Before the step, the right is untouched.
        assert!((output[400 + latency][1] - 0.25).abs() < 1e-7);
    }

    #[test]
    fn a_loud_step_is_turned_down_by_a_ramp_and_recovers_afterwards() {
        let mut limiter = Limiter::new(RATE);
        let latency = limiter.latency();
        let mut input = vec![0.5_f32; 800];
        input.extend(vec![3.0_f32; 800]);
        input.extend(vec![0.5_f32; 8000]);
        let output = run(&mut limiter, &input);
        // Before the step: unchanged. During it: held at the threshold.
        assert!((output[400 + latency] - 0.5).abs() < 1e-6);
        assert!((output[1200 + latency] - THRESHOLD).abs() < 1e-4);
        // The attack ramps the quiet samples just before the step down, never jumping.
        let ramp = &output[800..800 + latency];
        assert!(ramp.windows(2).all(|pair| pair[1] <= pair[0] + 1e-6));
        assert!(ramp.last().unwrap() < &0.5);
        // A second after the step ends (more than six release time constants), it is back.
        assert!((output.last().unwrap() - 0.5).abs() < 1e-3);
    }

    #[test]
    fn reset_silences_the_delay_line() {
        let mut limiter = Limiter::new(RATE);
        run(&mut limiter, &[0.8; 10]);
        limiter.reset();
        assert!(run(&mut limiter, &[0.0; 40]).iter().all(|s| *s == 0.0));
    }
}
