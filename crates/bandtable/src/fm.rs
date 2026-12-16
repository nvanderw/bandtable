//! Two-operator FM: a sine carrier whose phase is moved by a sine modulator (Chowning, "The
//! synthesis of complex audio spectra by means of frequency modulation", 1973; the DX7's way of
//! doing it). The modulator runs at `ratio` times the carrier's frequency, and the index is the peak
//! phase deviation in radians: a whole-number ratio gives harmonic partials, others bells and
//! metal.
//!
//! **No aliasing.** FM spreads a sine into sidebands at the carrier plus and minus whole multiples
//! of the modulator's frequency, with strength given by Bessel functions of the index. Carson's rule
//! puts most of the power within index + 1 multiples; a sideband is below −80 dB, as the alias test
//! asks, only beyond about [`orders`] of them. So the index is capped, as often as the pitch is
//! applied, to the largest one whose sidebands all stay under [`LIMIT_SHARE`] of the sample rate at
//! the frequency the voice sounds now: low notes keep their whole index, high notes lose brightness
//! instead of aliasing.

use libm::{cbrtf, pow};

use crate::cast::narrow;
use crate::finish::mix_fm;
use crate::oscillator::lookup;
use crate::wavetable::WAVETABLE_MAKE_UP_DB;

/// The highest frequency a sideband may reach, as a share of the sample rate (Nyquist is 0.5).
const LIMIT_SHARE: f32 = 0.45;

/// The FM pair's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FmConfig {
    /// The share of the oscillator that is the FM pair, 0 to 1. At 0 it is skipped altogether.
    pub level: f32,
    /// The modulator's frequency over the carrier's.
    pub ratio: f32,
    /// The peak phase deviation of the carrier, in radians, when nothing moves it.
    pub index: f32,
}

/// How many multiples of the modulator's frequency the sidebands of `index` reach, to −80 dB:
/// the index itself, the fall-off of the Bessel functions beyond it (about a cube root of the
/// index), and a margin.
fn orders(index: f32) -> f32 {
    index + 5.0 * cbrtf(index) + 2.0
}

/// The largest index up to `wanted` whose sidebands stay under the limit, for a carrier of
/// `carrier_hz` and a modulator `ratio` times that, at `sample_rate`. 0 when not even the first
/// sidebands fit.
pub(crate) fn capped_index(wanted: f32, (carrier_hz, ratio): (f32, f32), sample_rate: f32) -> f32 {
    let available = (LIMIT_SHARE * sample_rate / carrier_hz.max(1.0) - 1.0) / ratio;
    if orders(wanted) <= available {
        return wanted;
    }
    if orders(0.0) > available {
        return 0.0;
    }
    let (mut low, mut high) = (0.0_f32, wanted);
    for _ in 0..12 {
        let middle = f32::midpoint(low, high);
        if orders(middle) <= available {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

/// The FM pair of a voice: two phases, and the carrier's step and the index in use, which are
/// renewed whenever the pitch is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fm {
    carrier: f64,
    modulator: f64,
    /// The carrier's phase step each sample, in cycles.
    step: f64,
    /// The index in use: the wanted one, capped.
    index: f32,
    sample_rate: f32,
    /// The pair's level against the wavetables': it cancels the master gain's make-up for their
    /// loudness gains, which do not apply to FM, so an FM voice's level does not depend on it.
    gain: f32,
}

impl Fm {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            carrier: 0.0,
            modulator: 0.0,
            step: 0.0,
            index: 0.0,
            sample_rate,
            gain: narrow(pow(10.0, -WAVETABLE_MAKE_UP_DB / 20.0)),
        }
    }

    /// Starts a note: both phases at zero.
    pub(crate) const fn start(&mut self) {
        self.carrier = 0.0;
        self.modulator = 0.0;
    }

    /// Takes the frequency the voice sounds at now (the note's `base_hz` moved by `semitones`) and
    /// the index wanted (already summed with what the slots add), and caps the index. A carrier at
    /// or past Nyquist is silent. Does nothing while the level is 0: the pair does not run.
    pub(crate) fn retune(&mut self, (base_hz, semitones): (f32, f32), (level, ratio): (f32, f32), wanted: f32) {
        if level <= 0.0 {
            return;
        }
        let carrier_hz = base_hz * libm::exp2f(semitones / 12.0);
        let step = f64::from(carrier_hz) / f64::from(self.sample_rate);
        self.step = if step < 0.5 { step } else { 0.0 };
        self.index = if self.step > 0.0 {
            capped_index(wanted.max(0.0), (carrier_hz, ratio), self.sample_rate)
        } else {
            0.0
        };
    }

    /// The oscillator's two channels with `level` (0 to 1) of the pair in them, a crossfade: 1
    /// is the pair alone, centred. At level 0 the channels pass untouched and the pair does not run.
    pub(crate) fn mix(&mut self, [left, right]: [f32; 2], (level, ratio): (f32, f32), sine: &[f32]) -> [f32; 2] {
        if level <= 0.0 {
            return [left, right];
        }
        let sample = self.next(sine, ratio) * self.gain;
        mix_fm([left, right], level.min(1.0), sample)
    }

    /// The next sample, −1 to 1, from the shared sine table.
    pub(crate) fn next(&mut self, sine: &[f32], ratio: f32) -> f32 {
        if self.step <= 0.0 {
            return 0.0;
        }
        let deviation = f64::from(self.index * lookup(sine, self.modulator)) / core::f64::consts::TAU;
        let sample = lookup(sine, wrap(self.carrier + deviation));
        self.carrier = wrap(self.carrier + self.step);
        self.modulator = wrap(self.modulator + self.step * f64::from(ratio));
        sample
    }
}

/// A phase brought into [0, 1).
fn wrap(phase: f64) -> f64 {
    phase - libm::floor(phase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cast::{index_to_f64, narrow};

    fn sine_table() -> alloc::vec::Vec<f32> {
        (0..=crate::wavetable::TABLE_SIZE)
            .map(|index| {
                narrow(libm::sin(
                    core::f64::consts::TAU * index_to_f64(index) / index_to_f64(crate::wavetable::TABLE_SIZE),
                ))
            })
            .collect()
    }

    #[test]
    fn a_cap_never_raises_the_index_and_never_lets_the_sidebands_pass_the_limit() {
        bandtable_proptest::check!(
            "fm_index_cap",
            |source| (source.usize_in(20, 15_000), source.usize_in(1, 64), source.usize_in(0, 100)),
            |&(carrier, ratio_quarters, index_tenths)| {
                let carrier_hz = f32::from(u16::try_from(carrier).unwrap_or(20));
                let ratio = f32::from(u16::try_from(ratio_quarters).unwrap_or(4)) / 4.0;
                let wanted = f32::from(u16::try_from(index_tenths).unwrap_or(0)) / 10.0;
                let capped = capped_index(wanted, (carrier_hz, ratio), 48_000.0);
                let reach = carrier_hz * (1.0 + ratio * orders(capped));
                capped <= wanted && capped >= 0.0 && (capped == 0.0 || reach <= LIMIT_SHARE * 48_000.0 * 1.001)
            }
        );
    }

    #[test]
    fn a_low_note_keeps_its_whole_index_and_a_high_one_loses_some() {
        assert_eq!(capped_index(2.0, (110.0, 1.0), 48_000.0).to_bits(), 2.0_f32.to_bits());
        let high = capped_index(8.0, (6000.0, 3.0), 48_000.0);
        assert!(high < 8.0, "{high}");
        assert_eq!(capped_index(5.0, (20_000.0, 1.0), 48_000.0).to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn an_index_of_zero_is_a_plain_sine_at_the_carrier() {
        let table = sine_table();
        let mut fm = Fm::new(48_000.0);
        fm.start();
        fm.retune((480.0, 0.0), (1.0, 3.0), 0.0);
        for step in 0..200_u32 {
            let expected = narrow(libm::sin(core::f64::consts::TAU * 480.0 * f64::from(step) / 48_000.0));
            assert!((fm.next(&table, 3.0) - expected).abs() < 1e-4, "{step}");
        }
    }
}
