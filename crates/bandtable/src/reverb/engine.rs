//! Feedback delay network engine for [`Reverb`].

use alloc::vec;
use alloc::vec::Vec;

use super::settings::{InvalidReverb, MAX_PRE_DELAY_SECONDS, MAX_ROOM_SIZE, ReverbSettings};
use crate::cast::{floor_index, index_to_f64, narrow};

/// How many delay lines the network has.
const LINES: usize = 8;

/// The line lengths at size 1, in seconds: spread between about 30 and 75 ms, and made mutually
/// prime in samples by [`Reverb::new`].
const BASE_LENGTHS: [f64; LINES] = [0.0297, 0.0371, 0.0411, 0.0437, 0.0533, 0.0599, 0.0677, 0.0731];

/// The early reflections after the pre-delay: (seconds, gain); odd taps go left, even right.
const EARLY: [(f64, f32); 8] = [
    (0.0071, 0.42),
    (0.0113, 0.36),
    (0.0173, 0.31),
    (0.0229, 0.27),
    (0.0293, 0.22),
    (0.0371, 0.18),
    (0.0433, 0.15),
    (0.0531, 0.12),
];

/// The longest early reflection, which bounds the tap buffer.
const EARLY_MAX_SECONDS: f64 = 0.06;

/// How quickly the wet level follows the switch and the wet setting, in seconds.
const WET_RAMP_SECONDS: f32 = 0.05;

/// Output tap signs for the left and the right: orthogonal, so the two sides are decorrelated.
const LEFT_TAPS: [f32; LINES] = [1.0, 1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0];
const RIGHT_TAPS: [f32; LINES] = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0];

/// One delay line of the network, with its damping filter.
#[derive(Clone, Debug)]
struct Line {
    buffer: Vec<f32>,
    /// The line's length in samples (at most the buffer's).
    length: usize,
    position: usize,
    /// The damping filter `y = b0·x + a1·y₋₁`.
    b0: f32,
    a1: f32,
    filtered: f32,
}

impl Line {
    fn new(capacity: usize) -> Self {
        Self {
            buffer: vec![0.0; capacity.max(1)],
            length: 1,
            position: 0,
            b0: 0.0,
            a1: 0.0,
            filtered: 0.0,
        }
    }

    /// The delayed sample, damped.
    fn read(&mut self) -> f32 {
        let delayed = self.buffer.get(self.position).copied().unwrap_or(0.0);
        self.filtered = self.b0 * delayed + self.a1 * self.filtered;
        self.filtered
    }

    /// Writes the next input and moves on.
    fn write(&mut self, value: f32) {
        if let Some(slot) = self.buffer.get_mut(self.position) {
            *slot = value;
        }
        self.position = self.position.wrapping_add(1);
        if self.position >= self.length {
            self.position = 0;
        }
    }

    fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.position = 0;
        self.filtered = 0.0;
    }
}

/// The reverberator.
#[derive(Clone, Debug)]
pub(crate) struct Reverb {
    sample_rate: f32,
    settings: ReverbSettings,
    lines: [Line; LINES],
    /// The mono input, delayed: the pre-delay and the early reflections read from it.
    input: Vec<f32>,
    input_position: usize,
    /// The wet level now, ramping toward the setting (or 0 when off).
    wet: f32,
    wet_step: f32,
    /// Whether the network is running; when not, it is cleared before it starts again.
    running: bool,
}

/// Seconds to whole samples at `sample_rate`, at least one.
fn samples(seconds: f64, sample_rate: f32) -> usize {
    floor_index(seconds * f64::from(sample_rate) + 0.5).max(1)
}

/// Whether `value` is prime (by trial division: line lengths are a few thousand samples).
const fn is_prime(value: usize) -> bool {
    if value < 2 {
        return false;
    }
    let mut divisor = 2_usize;
    while divisor.saturating_mul(divisor) <= value {
        if value.is_multiple_of(divisor) {
            return false;
        }
        divisor = divisor.saturating_add(1);
    }
    true
}

/// The smallest prime at or above `value` that is not already taken.
fn next_prime(value: usize, taken: &[usize]) -> usize {
    let mut candidate = value.max(2);
    while !is_prime(candidate) || taken.contains(&candidate) {
        candidate = candidate.saturating_add(1);
    }
    candidate
}

impl Reverb {
    /// A reverb, off, with every buffer allocated for the largest settings. This allocates.
    /// Caller (`Synth::new`) validates `sample_rate` within `[MIN_SAMPLE_RATE, MAX_SAMPLE_RATE]`.
    #[must_use]
    pub(crate) fn new(sample_rate: f32) -> Self {
        let largest = f64::from(MAX_ROOM_SIZE);
        // Room above the longest length for rounding it up to a prime.
        let lines = BASE_LENGTHS.map(|seconds| Line::new(samples(seconds * largest, sample_rate).saturating_add(64)));
        let input_length = samples(f64::from(MAX_PRE_DELAY_SECONDS) + EARLY_MAX_SECONDS, sample_rate).saturating_add(2);
        let mut reverb = Self {
            sample_rate,
            settings: ReverbSettings::default(),
            lines,
            input: vec![0.0; input_length],
            input_position: 0,
            wet: 0.0,
            wet_step: (1.0 / (WET_RAMP_SECONDS * sample_rate)).clamp(0.0, 1.0),
            running: false,
        };
        reverb.tune();
        reverb
    }

    /// The settings.
    #[must_use]
    pub(crate) const fn settings(&self) -> ReverbSettings {
        self.settings
    }

    /// Changes the settings. A change of size clears the network (its line lengths change).
    /// Allocates nothing.
    ///
    /// # Errors
    ///
    /// [`InvalidReverb`] for a setting out of range or not finite; nothing changes.
    pub(crate) fn set(&mut self, settings: ReverbSettings) -> Result<(), InvalidReverb> {
        settings.validate()?;
        let resized = (settings.size - self.settings.size).abs() > f32::EPSILON;
        self.settings = settings;
        self.tune();
        if resized {
            self.clear_network();
        }
        Ok(())
    }

    /// Line lengths and damping filters from the settings.
    fn tune(&mut self) {
        let mut taken = [0_usize; LINES];
        let size = f64::from(self.settings.size);
        for (index, (line, base)) in self.lines.iter_mut().zip(BASE_LENGTHS).enumerate() {
            let wanted = samples(base * size, self.sample_rate);
            let length = next_prime(wanted, &taken).min(line.buffer.len());
            if let Some(slot) = taken.get_mut(index) {
                *slot = length;
            }
            line.length = length;
            line.position = line.position.min(length.saturating_sub(1));
            let decay = |seconds: f32| -> f32 {
                // 60 dB of decay over `seconds`: the gain per pass of `length` samples.
                let passes = f64::from(seconds) * f64::from(self.sample_rate) / index_to_f64(length);
                narrow(libm::pow(10.0, -3.0 / passes))
            };
            let low = decay(self.settings.decay_low);
            let high = decay(self.settings.decay_high).min(low);
            // A one-pole low-pass with gain `high` at Nyquist, whose pole is placed so that the loop
            // of delay and filter decays by `low` a pass at DC. A gain of `low` at DC (Jot's design)
            // would ignore the filter's own delay there, a1/(1 − a1) samples, which outgrows the
            // line when `high` is far below `low` (plans/archive/synth-polish.md, P.6). The loop's real pole
            // r = low^(1/length) solves r^(length−1)·(r − a1) = b0, with b0 = high·(1 + a1).
            let per_sample = libm::powf(low, 1.0 / narrow(index_to_f64(length)));
            line.a1 = (low - high) / (low / per_sample + high);
            line.b0 = high * (1.0 + line.a1);
        }
    }

    /// Silences the network and the input history (the stop button, and before restarting).
    pub(crate) fn clear(&mut self) {
        self.clear_network();
        self.input.fill(0.0);
        self.input_position = 0;
    }

    fn clear_network(&mut self) {
        for line in &mut self.lines {
            line.clear();
        }
    }

    /// The wet level the ramp heads for: the setting while on, 0 while off.
    const fn target(&self) -> f32 {
        if self.settings.enabled { self.settings.wet } else { 0.0 }
    }

    /// Takes the next dry frame and returns the dry frame plus the reverb. With the reverb off
    /// and its tail faded out, the frame comes back unchanged.
    pub(crate) fn process(&mut self, dry: [f32; 2]) -> [f32; 2] {
        let target = self.target();
        if !self.running {
            if target <= 0.0 {
                return dry;
            }
            // Starting again: no stale tail.
            self.clear();
            self.running = true;
        }
        self.wet += (target - self.wet) * self.wet_step;
        if target <= 0.0 && self.wet < 1e-5 {
            self.running = false;
            self.wet = 0.0;
            return dry;
        }
        let [left, right] = self.wet_frame(f32::midpoint(dry[0], dry[1]));
        [dry[0] + self.wet * left, dry[1] + self.wet * right]
    }

    /// The input `offset` samples before the newest one.
    fn input_before(&self, offset: usize) -> f32 {
        let length = self.input.len().max(1);
        let back = offset.min(length.saturating_sub(1));
        let index = self.input_position.wrapping_add(length).wrapping_sub(back).rem_euclid(length);
        self.input.get(index).copied().unwrap_or(0.0)
    }

    /// The reverb of one mono input sample, left and right.
    fn wet_frame(&mut self, input: f32) -> [f32; 2] {
        if let Some(slot) = self.input.get_mut(self.input_position) {
            *slot = input;
        }
        // A pre-delay of zero still reads the sample just written.
        let pre_delay = floor_index(f64::from(self.settings.pre_delay) * f64::from(self.sample_rate));
        let delayed = self.input_before(pre_delay);
        let mut early = [0.0_f32; 2];
        for (tap, (seconds, gain)) in EARLY.iter().enumerate() {
            let offset = pre_delay.saturating_add(samples(*seconds, self.sample_rate));
            let sample = self.input_before(offset);
            if let Some(side) = early.get_mut(tap.rem_euclid(2)) {
                *side += sample * gain;
            }
        }
        self.input_position = self.input_position.wrapping_add(1).rem_euclid(self.input.len().max(1));
        let late = self.network(delayed);
        [early[0] + late[0], early[1] + late[1]]
    }

    /// One step of the feedback delay network for `input`; returns its left and right taps.
    fn network(&mut self, input: f32) -> [f32; 2] {
        let mut outputs = [0.0_f32; LINES];
        for (output, line) in outputs.iter_mut().zip(self.lines.iter_mut()) {
            *output = line.read();
        }
        let fed_back = householder(outputs);
        let mut taps = [0.0_f32; 2];
        for (index, ((line, output), back)) in self.lines.iter_mut().zip(outputs).zip(fed_back).enumerate() {
            let sign = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
            line.write(back + sign * input);
            taps[0] += LEFT_TAPS.get(index).copied().unwrap_or(0.0) * output;
            taps[1] += RIGHT_TAPS.get(index).copied().unwrap_or(0.0) * output;
        }
        let scale = 1.0 / narrow(libm::sqrt(index_to_f64(LINES)));
        [taps[0] * scale, taps[1] * scale]
    }
}

/// The Householder reflection `A·x = x − (2/N)·Σx`: orthogonal, so it keeps the energy of the
/// lines' outputs while mixing every line into every other.
fn householder(values: [f32; LINES]) -> [f32; LINES] {
    let correction = 2.0 / narrow(index_to_f64(LINES)) * values.iter().sum::<f32>();
    values.map(|value| value - correction)
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::super::{REVERB_PARAMS, REVERB_PRESETS};
    use super::*;

    /// Renders an impulse through a reverb with `settings` for `seconds`; returns the wet output.
    fn impulse_response(settings: ReverbSettings, rate: f32, seconds: f32) -> Vec<[f32; 2]> {
        let mut reverb = Reverb::new(rate);
        reverb.set(settings).unwrap();
        // Let the wet level reach its setting before the impulse.
        for _ in 0..floor_index(f64::from(rate)) {
            reverb.process([0.0, 0.0]);
        }
        let count = floor_index(f64::from(rate * seconds));
        (0..count)
            .map(|index| reverb.process(if index == 0 { [1.0, 1.0] } else { [0.0, 0.0] }))
            .collect()
    }

    /// The reverberation time from an impulse response: the Schroeder backward-integrated energy
    /// decay, its slope between −5 and −35 dB (T30), extrapolated to 60 dB.
    fn rt60(response: &[[f32; 2]], rate: f32) -> f64 {
        let energy: Vec<f64> = response
            .iter()
            .map(|[l, r]| f64::from(*l).powi(2) + f64::from(*r).powi(2))
            .collect();
        // remaining[n] = the energy from frame n to the end (Schroeder's backward integral).
        let mut remaining: Vec<f64> = energy
            .iter()
            .rev()
            .scan(0.0, |sum, value| {
                *sum += value;
                Some(*sum)
            })
            .collect();
        remaining.reverse();
        let total = remaining[0];
        let level = |index: usize| 10.0 * (remaining[index] / total).log10();
        let at = |decibels: f64| (0..energy.len()).find(|index| level(*index) <= decibels).unwrap();
        let (start, end) = (at(-5.0), at(-35.0));
        let seconds = |frames: usize| f64::from(u32::try_from(frames).unwrap()) / f64::from(rate);
        2.0 * (seconds(end) - seconds(start))
    }

    fn flat(decay: f32) -> ReverbSettings {
        ReverbSettings {
            enabled: true,
            wet: 1.0,
            decay_low: decay,
            decay_high: decay,
            pre_delay: 0.01,
            size: 1.0,
        }
    }

    #[test]
    fn the_feedback_matrix_is_orthogonal() {
        // AᵀA = I: the columns A·eᵢ are orthonormal.
        let columns: Vec<[f32; LINES]> = (0..LINES)
            .map(|index| {
                let mut unit = [0.0_f32; LINES];
                unit[index] = 1.0;
                householder(unit)
            })
            .collect();
        let dot = |a: &[f32; LINES], b: &[f32; LINES]| -> f32 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
        let pairs = columns
            .iter()
            .enumerate()
            .flat_map(|(i, first)| columns.iter().enumerate().map(move |(j, second)| (i, j, first, second)));
        for (i, j, first, second) in pairs {
            let expected = if i == j { 1.0 } else { 0.0 };
            let product = dot(first, second);
            assert!((product - expected).abs() < 1e-6, "({i}, {j}): {product}");
        }
    }

    #[test]
    fn the_measured_reverberation_time_is_within_ten_percent_of_the_setting() {
        for decay in [0.8_f32, 1.5, 3.0] {
            let response = impulse_response(flat(decay), 8000.0, decay * 2.5);
            let measured = rt60(&response, 8000.0);
            let error = (measured - f64::from(decay)).abs() / f64::from(decay);
            assert!(error < 0.1, "set {decay} s, measured {measured:.3} s");
        }
    }

    #[test]
    fn the_treble_dies_away_faster_than_the_bass() {
        let dark = ReverbSettings {
            decay_low: 3.0,
            decay_high: 0.6,
            ..flat(3.0)
        };
        let response = impulse_response(dark, 8000.0, 3.0);
        // A first difference keeps the treble; a running sum of two keeps the bass.
        let treble: Vec<[f32; 2]> = response
            .windows(2)
            .map(|pair| [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]])
            .collect();
        let bass: Vec<[f32; 2]> = response
            .windows(2)
            .map(|pair| [pair[1][0] + pair[0][0], pair[1][1] + pair[0][1]])
            .collect();
        assert!(rt60(&treble, 8000.0) < 0.7 * rt60(&bass, 8000.0));
    }

    #[test]
    fn the_left_and_right_tails_are_decorrelated() {
        let response = impulse_response(flat(2.0), 8000.0, 2.0);
        let tail = &response[1600..];
        let (mut left_right, mut left_left, mut right_right) = (0.0_f64, 0.0_f64, 0.0_f64);
        for [left, right] in tail {
            left_right += f64::from(*left) * f64::from(*right);
            left_left += f64::from(*left).powi(2);
            right_right += f64::from(*right).powi(2);
        }
        let correlation = left_right / (left_left * right_right).sqrt();
        assert!(correlation.abs() < 0.3, "correlation {correlation}");
    }

    #[test]
    fn switched_off_the_output_is_the_input_exactly() {
        bandtable_proptest::check!(
            "reverb_off_is_transparent",
            |source| source.vec_of(0, 300, |s| [f32::from(s.u8()) / 255.0, -f32::from(s.u8()) / 255.0]),
            |input| {
                let mut reverb = Reverb::new(8000.0);
                input.iter().all(|frame| {
                    let out = reverb.process(*frame);
                    out[0].to_bits() == frame[0].to_bits() && out[1].to_bits() == frame[1].to_bits()
                })
            }
        );
    }

    #[test]
    fn switching_on_and_off_never_jumps() {
        let mut reverb = Reverb::new(8000.0);
        let tone = |index: usize| narrow(libm::sin(index_to_f64(index) * 0.05)) * 0.5;
        let mut previous = [0.0_f32; 2];
        let mut largest = 0.0_f32;
        for index in 0..40_000 {
            if index == 4000 {
                reverb.set(CHURCH_FOR_TEST).unwrap();
            }
            if index == 20_000 {
                reverb
                    .set(ReverbSettings {
                        enabled: false,
                        ..CHURCH_FOR_TEST
                    })
                    .unwrap();
            }
            let dry = tone(index);
            let out = reverb.process([dry, dry]);
            // The change from the dry signal's own step: what the switch adds.
            let step = ((out[0] - previous[0]) - (dry - tone(index.saturating_sub(1)))).abs();
            largest = largest.max(step);
            previous = out;
        }
        assert!(largest < 0.05, "a jump of {largest}");
    }

    const CHURCH_FOR_TEST: ReverbSettings = super::super::settings::CHURCH;

    #[test]
    fn any_settings_stay_finite_and_die_away() {
        bandtable_proptest::check!(
            "reverb_any_settings_decay",
            |source| {
                REVERB_PARAMS.map(|spec| {
                    let fraction = f32::from(source.u8()) / 255.0;
                    spec.min + fraction * (spec.max - spec.min)
                })
            },
            stays_finite_and_decays,
        );
    }

    /// A burst through a reverb with these setting values (in table order, switched on): the
    /// output stays finite, and twice the longest decay time after the burst has ended and the
    /// pre-delay has passed, it is 60 dB below its peak. A decay time (RT60) counts from when the
    /// source stops, so the window starts there; counted from time zero, a 0.2 s room was checked
    /// before one decay time had passed. The score is the tail's level against the peak in decibels,
    /// which rises toward the failure at −60 dB (plans/property-search.md, G.4).
    fn stays_finite_and_decays(values: &[f32; 6]) -> bandtable_proptest::Scored<Result<(), String>> {
        const BURST: usize = 200;
        let mut settings = ReverbSettings::default();
        for (spec, value) in REVERB_PARAMS.iter().zip(values) {
            settings = settings.with(spec.id, *value).unwrap();
        }
        settings.enabled = true;
        let rate = 2000.0;
        let mut reverb = Reverb::new(rate);
        reverb.set(settings).unwrap();
        let longest = settings.decay_low.max(settings.decay_high);
        let frames = BURST.saturating_add(floor_index(f64::from(rate * (settings.pre_delay + longest * 2.0))));
        let levels: Vec<f32> = (0..frames)
            .map(|index| {
                let input = if index < BURST { 0.5 } else { 0.0 };
                let [left, right] = reverb.process([input, input]);
                if left.is_finite() && right.is_finite() {
                    left.abs().max(right.abs())
                } else {
                    f32::INFINITY
                }
            })
            .collect();
        let peak = levels.iter().copied().fold(0.0_f32, f32::max);
        let last = levels.iter().rev().take(200).copied().fold(0.0_f32, f32::max);
        let below_db = 20.0 * libm::log10f(peak / last);
        let verdict = if peak.is_finite() && last <= peak * 1e-3 {
            Ok(())
        } else {
            Err(format!(
                "peak {peak:e}, last {last:e}: {below_db:.1} dB below the peak after {frames} frames, not 60"
            ))
        };
        bandtable_proptest::Scored {
            score: -f64::from(below_db),
            verdict,
        }
    }

    #[test]
    fn invalid_settings_are_refused() {
        let mut reverb = Reverb::new(8000.0);
        let bad = ReverbSettings {
            wet: 2.0,
            ..ReverbSettings::default()
        };
        assert_eq!(reverb.set(bad), Err(InvalidReverb));
        assert_eq!(reverb.settings(), ReverbSettings::default());
        assert_eq!(ReverbSettings::default().with(9, 0.0), Err(InvalidReverb));
        assert_eq!(ReverbSettings::default().with(1, f32::NAN), Err(InvalidReverb));
        for preset in &REVERB_PRESETS {
            assert_eq!(preset.settings.validate(), Ok(()), "{}", preset.name);
        }
    }
}
