//! A resonant state-variable filter: low-pass, band-pass and high-pass from one structure.
//!
//! It is the zero-delay-feedback (trapezoidal) form of Zavalishin, *The Art of VA Filter Design*,
//! ch. 4, in Simper's arrangement of it: the analog filter's integrators are solved with the
//! bilinear transform, so the frequency response is the analog one with the cutoff pre-warped, and
//! the state stays bounded however fast the cutoff moves. Nothing here allocates.

use libm::{powf, sqrtf, tanf};

/// The lowest cutoff, in hertz.
pub(crate) const MIN_CUTOFF_HZ: f32 = 20.0;

/// The highest cutoff as a share of the sample rate. Keeping it below Nyquist keeps the
/// pre-warped coefficient finite.
const MAX_CUTOFF_SHARE: f32 = 0.45;

/// The highest frequency whose response is drawn, as a share of the sample rate.
const MAX_DRAWN_SHARE: f32 = 0.499;

/// The damping at no resonance: a Butterworth low-pass (a quality factor of 1/√2).
const DAMPING_AT_ZERO: f32 = core::f32::consts::SQRT_2;

/// The damping at full resonance, short of self-oscillation (a quality factor of 25).
const DAMPING_AT_ONE: f32 = 0.04;

/// What the filter does to the sound.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FilterMode {
    /// No filter: the oscillator's output is used as it is.
    #[default]
    Off,
    /// Passes what is below the cutoff.
    LowPass,
    /// Passes what is around the cutoff.
    BandPass,
    /// Passes what is above the cutoff.
    HighPass,
}

impl FilterMode {
    /// The mode a patch-table value names: 0 off, 1 low-pass, 2 band-pass, 3 high-pass. The table
    /// accepts only those whole numbers, so the value is read to the nearest.
    #[must_use]
    pub const fn from_value(value: f32) -> Self {
        if value < 0.5 {
            Self::Off
        } else if value < 1.5 {
            Self::LowPass
        } else if value < 2.5 {
            Self::BandPass
        } else {
            Self::HighPass
        }
    }

    /// Its value in the patch table.
    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::Off => 0.0,
            Self::LowPass => 1.0,
            Self::BandPass => 2.0,
            Self::HighPass => 3.0,
        }
    }
}

/// The filter's settings: where it cuts, how it resonates, and what moves the cutoff.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterConfig {
    /// The kind of filter; off skips it.
    pub mode: FilterMode,
    /// The cutoff in hertz when nothing moves it.
    pub cutoff_hz: f32,
    /// The resonance, 0 to 1.
    pub resonance: f32,
    /// How far the cutoff follows the note's frequency: 1 moves it an octave per octave.
    pub key_track: f32,
    /// How many octaves a velocity of 1 moves the cutoff.
    pub velocity_octaves: f32,
}

/// The damping `k` (the reciprocal of the quality factor) of a resonance from 0 to 1.
fn damping(resonance: f32) -> f32 {
    (DAMPING_AT_ZERO - DAMPING_AT_ONE) * (1.0 - resonance.clamp(0.0, 1.0)) + DAMPING_AT_ONE
}

/// The cutoff clamped into the range the filter works in at `sample_rate`.
fn clamp_cutoff(cutoff_hz: f32, sample_rate: f32) -> f32 {
    cutoff_hz.clamp(MIN_CUTOFF_HZ, MAX_CUTOFF_SHARE * sample_rate)
}

/// The pre-warped integrator gain of a cutoff.
fn prewarp(cutoff_hz: f32, sample_rate: f32) -> f32 {
    tanf(core::f32::consts::PI * clamp_cutoff(cutoff_hz, sample_rate) / sample_rate)
}

/// The coefficients of one cutoff and resonance.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Coefficients {
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl Coefficients {
    /// Coefficients for a cutoff (clamped into [20 Hz, 0.45 × the sample rate]) and a resonance.
    pub(crate) fn new(cutoff_hz: f32, resonance: f32, sample_rate: f32) -> Self {
        let g = prewarp(cutoff_hz, sample_rate);
        let k = damping(resonance);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self { a1, a2, a3: g * a2, k }
    }
}

/// The filter of a voice: one state for the left channel and one for the right, sharing the
/// coefficients. A voice with one copy has one signal, and is filtered once.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct StereoFilter {
    left: Svf,
    right: Svf,
}

impl StereoFilter {
    /// Clears both states.
    pub(crate) const fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
    }

    /// The two channels through the filter; `stereo` is whether they differ.
    pub(crate) fn process(&mut self, [left, right]: [f32; 2], c: &Coefficients, mode: FilterMode, stereo: bool) -> [f32; 2] {
        let left = self.left.process(left, c, mode);
        if stereo {
            [left, self.right.process(right, c, mode)]
        } else {
            [left, left]
        }
    }
}

/// The two integrator states of a filter.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// Clears the state, so a new note starts without the last one's ringing.
    pub(crate) const fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// The filtered sample for `input`. `mode` off passes the input through.
    pub(crate) fn process(&mut self, input: f32, c: &Coefficients, mode: FilterMode) -> f32 {
        let v3 = input - self.ic2;
        let band = c.a1 * self.ic1 + c.a2 * v3;
        let low = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = 2.0 * band - self.ic1;
        self.ic2 = 2.0 * low - self.ic2;
        match mode {
            FilterMode::Off => input,
            FilterMode::LowPass => low,
            FilterMode::BandPass => band,
            FilterMode::HighPass => input - c.k * band - low,
        }
    }
}

/// The filter's gain in decibels at `frequency_hz`, for the editor to draw.
///
/// The trapezoidal filter is the analog one at the pre-warped cutoff, so the magnitude is the
/// analog filter's at the pre-warped frequency `w = tan(πf/fs) / tan(πfc/fs)`.
#[must_use]
fn response_db(mode: FilterMode, (cutoff_hz, resonance): (f32, f32), sample_rate: f32, frequency_hz: f32) -> f32 {
    // Just below Nyquist, where the tangent is still finite.
    let frequency = frequency_hz.clamp(0.0, MAX_DRAWN_SHARE * sample_rate);
    let w = tanf(core::f32::consts::PI * frequency / sample_rate) / prewarp(cutoff_hz, sample_rate);
    let k = damping(resonance);
    let stiffness = 1.0 - w * w;
    let denominator = sqrtf(stiffness * stiffness + k * w * k * w);
    let gain = match mode {
        FilterMode::Off => return 0.0,
        FilterMode::LowPass => 1.0 / denominator,
        FilterMode::BandPass => w / denominator,
        FilterMode::HighPass => w * w / denominator,
    };
    20.0 * libm::log10f(gain.max(1.0e-6))
}

/// The highest frequency of the drawn response, in hertz.
const DRAWN_MAX_HZ: f32 = 20_000.0;

/// Fills `out` with the response in decibels at frequencies spaced evenly on a logarithmic scale
/// from 20 Hz to 20 kHz, both ends included: what the editor draws.
pub fn response_curve(mode: FilterMode, setting: (f32, f32), sample_rate: f32, out: &mut [f32]) {
    // At most a few hundred points are drawn, far fewer than 65,536.
    let last = f32::from(u16::try_from(out.len().saturating_sub(1)).unwrap_or(u16::MAX).max(1));
    for (index, slot) in (0_u16..).zip(out.iter_mut()) {
        let frequency = MIN_CUTOFF_HZ * powf(DRAWN_MAX_HZ / MIN_CUTOFF_HZ, f32::from(index) / last);
        *slot = response_db(mode, setting, sample_rate, frequency);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// A value from 0 to 1 in thousandths.
    fn unit(thousandths: usize) -> f32 {
        f32::from(u16::try_from(thousandths).unwrap_or(0)) / 1000.0
    }

    /// The settled output of a filter on a constant input of 1.
    fn settled(mode: FilterMode, cutoff_hz: f32, resonance: f32) -> f32 {
        let c = Coefficients::new(cutoff_hz, resonance, RATE);
        let mut filter = Svf::default();
        let mut out = 0.0;
        for _ in 0..200_000 {
            out = filter.process(1.0, &c, mode);
        }
        out
    }

    #[test]
    fn the_low_pass_has_unit_gain_at_dc_and_the_high_pass_none_at_every_resonance() {
        bandtable_proptest::check!(
            "filter_dc_gain",
            |source| (source.usize_in(20, 20_000), source.usize_in(0, 1000)),
            |&(cutoff, resonance)| {
                let cutoff = f32::from(u16::try_from(cutoff).unwrap_or(20));
                (settled(FilterMode::LowPass, cutoff, unit(resonance)) - 1.0).abs() < 1e-3
                    && settled(FilterMode::HighPass, cutoff, unit(resonance)).abs() < 1e-3
                    && settled(FilterMode::BandPass, cutoff, unit(resonance)).abs() < 1e-3
            }
        );
    }

    #[test]
    fn off_passes_the_input_through_untouched() {
        let c = Coefficients::new(1000.0, 0.5, RATE);
        let mut filter = Svf::default();
        for step in 0..100_u16 {
            let input = f32::from(step) / 50.0 - 1.0;
            assert_eq!(filter.process(input, &c, FilterMode::Off).to_bits(), input.to_bits());
        }
    }

    /// A sample's size, a sample that is not finite counting as infinite.
    fn magnitude(sample: f32) -> f32 {
        if sample.is_finite() { sample.abs() } else { f32::INFINITY }
    }

    #[test]
    fn the_output_stays_bounded_and_finite_when_the_cutoff_and_resonance_change_every_sample() {
        bandtable_proptest::check!(
            "filter_stable_under_fast_modulation",
            |source| source.vec_of(1000, 3000, |s| (
                s.usize_in(0, 3),
                s.usize_in(0, 25_000),
                s.usize_in(0, 1000),
                s.i32_in(-1000, 1000)
            )),
            |steps| {
                let mut filter = Svf::default();
                // The search climbs the peak (plans/property-search.md, G.4); a NaN is a failure at once.
                let peak = steps.iter().fold(0.0_f32, |peak, &(mode, cutoff, resonance, input)| {
                    let mode = FilterMode::from_value(f32::from(u8::try_from(mode).unwrap_or(0)));
                    let cutoff = f32::from(u16::try_from(cutoff).unwrap_or(0));
                    let c = Coefficients::new(cutoff, unit(resonance), RATE);
                    let input = f32::from(i16::try_from(input).unwrap_or(0)) / 1000.0;
                    peak.max(magnitude(filter.process(input, &c, mode)))
                });
                bandtable_proptest::Scored {
                    score: f64::from(peak),
                    verdict: peak < 1000.0,
                }
            }
        );
    }

    /// The measured gain in decibels of a sine at `frequency_hz` through the filter.
    fn measured_db(mode: FilterMode, (cutoff_hz, resonance): (f32, f32), frequency_hz: f32) -> f32 {
        let c = Coefficients::new(cutoff_hz, resonance, RATE);
        let mut filter = Svf::default();
        let step = core::f32::consts::TAU * frequency_hz / RATE;
        let mut peak = 0.0_f32;
        let mut phase = 0.0_f32;
        for index in 0..40_000_u32 {
            let out = filter.process(libm::sinf(phase), &c, mode);
            phase += step;
            if phase > core::f32::consts::TAU {
                phase -= core::f32::consts::TAU;
            }
            if index >= 30_000 {
                peak = peak.max(out.abs());
            }
        }
        20.0 * libm::log10f(peak.max(1.0e-9))
    }

    #[test]
    fn the_drawn_response_matches_the_rendered_filter_within_half_a_decibel() {
        bandtable_proptest::check!(
            "filter_response_matches_render",
            |source| (
                source.usize_in(1, 3),
                source.usize_in(200, 12_000),
                source.usize_in(0, 800),
                source.usize_in(100, 20_000)
            ),
            |&(mode, cutoff, resonance, frequency)| {
                let mode = FilterMode::from_value(f32::from(u8::try_from(mode).unwrap_or(1)));
                let cutoff = f32::from(u16::try_from(cutoff).unwrap_or(1000));
                let frequency = f32::from(u16::try_from(frequency).unwrap_or(1000));
                let setting = (cutoff, unit(resonance));
                let drawn = response_db(mode, setting, RATE, frequency);
                // Nothing below −60 dB can be measured against the sine's own rounding.
                drawn < -60.0 || (drawn - measured_db(mode, setting, frequency)).abs() < 0.5
            }
        );
    }
}
