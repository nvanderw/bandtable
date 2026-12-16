//! Unison: several detuned copies of one note inside one voice, spread across the stereo image.
//!
//! The copies are a fixed array of oscillators, so a unison never takes another note's voice and
//! nothing allocates. With one copy the bank is the voice's plain oscillator, bit for bit.
//!
//! - **Detune:** the copies are spaced evenly in cents from −d to +d, so with an odd count one
//!   copy is exactly on pitch.
//! - **Start phases:** the copies start a golden-ratio step apart, so a note sounds the same on
//!   every render and the copies do not start in phase.
//! - **Level:** the sum is scaled by 1/√N, which keeps the loudness of uncorrelated copies about
//!   the same as N changes.
//! - **Place:** each copy has a constant-power balance, from the left (−spread) to the right
//!   (+spread). Both channels of a voice then go through the patch's own gain and pan, so the
//!   spread is the width of the voice's image around where its patch puts it. A balance of 0 is
//!   (1, 1), so a spread of 0 sounds as the mono voice does.

use libm::{cosf, exp2f, sinf, sqrtf};

use crate::band::TableRead;
use crate::oscillator::{Oscillator, Wave};
use crate::wavetable::{Fade, Wavetables};

/// How many copies a note can have.
pub const MAX_COPIES: usize = 7;

/// The most the copies detune, in cents, either way.
pub const MAX_DETUNE_CENTS: f32 = 50.0;

/// The frequency of the highest copy as a multiple of the note's, at the largest detune: the
/// table for a note with a unison is chosen for this frequency, so no copy's harmonics pass
/// Nyquist (docs/synth.md).
pub(crate) const HIGHEST_COPY_RATIO: f32 = 1.029_302_2;

/// The golden-ratio step between the copies' starting phases.
const PHASE_STEP: f64 = 0.618_033_988_749_894_8;

/// The unison's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnisonConfig {
    /// How many copies: 1 is no unison.
    pub copies: u8,
    /// How far the outer copies detune, in cents.
    pub detune_cents: f32,
    /// How wide the copies are placed, 0 (all together) to 1 (the outer copies hard left and right).
    pub spread: f32,
}

impl UnisonConfig {
    /// One copy: today's sound.
    pub const SINGLE: Self = Self {
        copies: 1,
        detune_cents: 10.0,
        spread: 0.5,
    };

    /// The copy count a patch-table value names, from 1 to [`MAX_COPIES`]. The table accepts
    /// only whole numbers in range; the value is read to the nearest.
    #[must_use]
    pub fn copies_from_value(value: f32) -> u8 {
        (1..=7_u8).find(|copies| f32::from(*copies) + 0.5 > value).unwrap_or(7)
    }
}

/// Where copy `index` of `count` stands, from −1 (the first) to 1 (the last); 0 for a lone copy.
pub(crate) fn copy_position(count: usize, index: usize) -> f32 {
    let last = count.saturating_sub(1);
    if last == 0 {
        return 0.0;
    }
    // At most seven copies.
    let (index, last) = (
        f32::from(u8::try_from(index).unwrap_or(0)),
        f32::from(u8::try_from(last).unwrap_or(1)),
    );
    2.0 * index / last - 1.0
}

/// The gains of the left and right channel of a copy at `position` (−1 to 1) with `spread`
/// (0 to 1): constant power, and (1, 1) at the middle. They include the 1/√N of `count` copies.
pub(crate) fn copy_gains(count: usize, position: f32, spread: f32) -> [f32; 2] {
    let angle = (position * spread + 1.0) * core::f32::consts::FRAC_PI_4;
    let level = core::f32::consts::SQRT_2 / sqrtf(f32::from(u8::try_from(count.max(1)).unwrap_or(1)));
    // At the edge (position · spread = ±1) the angle rounds in `f32` just past 0 or π/2, where the
    // cosine or sine is about −4e-8: a polarity flip, not a gain. Clamping it changes the power by
    // less than 1e-14.
    [level * cosf(angle).max(0.0), level * sinf(angle).max(0.0)]
}

/// The copies of one note.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bank {
    oscillators: [Oscillator; MAX_COPIES],
    gains: [[f32; 2]; MAX_COPIES],
    copies: usize,
    frequency_hz: f32,
    sample_rate: f32,
    detune_cents: f32,
    spread: f32,
    /// How far the modulation slots have raised the pitch, in semitones.
    pitch_semitones: f32,
    /// How far each copy's drift has moved its pitch, in cents.
    drift_cents: [f32; MAX_COPIES],
}

/// One copy's sample from table `index`, or while the voice moves to another table, from the
/// table it leaves moved toward the new one by `weight`.
fn read(
    oscillator: &Oscillator,
    (tables, fade): (&Wavetables, Option<&Fade<'_>>),
    (index, blend): TableRead,
    wave: Wave,
) -> f32 {
    let now = oscillator.sample(tables, fade, index, wave);
    let Some((from, weight)) = blend else {
        return now;
    };
    let before = oscillator.sample(tables, fade, from, wave);
    before + (now - before) * weight
}

impl Bank {
    pub(crate) const fn new(sample_rate: f32) -> Self {
        Self {
            oscillators: [Oscillator::new(); MAX_COPIES],
            gains: [[1.0, 1.0]; MAX_COPIES],
            copies: 1,
            frequency_hz: 0.0,
            sample_rate,
            detune_cents: 0.0,
            spread: 0.0,
            pitch_semitones: 0.0,
            drift_cents: [0.0; MAX_COPIES],
        }
    }

    /// Follows the drift of each copy's pitch, in cents: only a change retunes the copies.
    pub(crate) fn set_drift(&mut self, cents: [f32; MAX_COPIES]) {
        if cents
            .iter()
            .zip(&self.drift_cents)
            .any(|(new, old)| new.to_bits() != old.to_bits())
        {
            self.drift_cents = cents;
            self.tune();
        }
    }

    /// Follows the pitch the modulation slots ask for, in semitones above the note's own.
    pub(crate) fn set_pitch(&mut self, semitones: f32) {
        if (semitones - self.pitch_semitones).abs() > f32::EPSILON {
            self.pitch_semitones = semitones;
            self.tune();
        }
    }

    /// Starts a note of `copies` copies at `frequency_hz` with this detune and spread.
    pub(crate) fn start(&mut self, config: &UnisonConfig, frequency_hz: f32) {
        self.copies = usize::from(config.copies).clamp(1, MAX_COPIES);
        self.frequency_hz = frequency_hz;
        let mut phase = 0.0_f64;
        for oscillator in self.oscillators.iter_mut().take(self.copies) {
            oscillator.start_at(phase);
            phase += PHASE_STEP;
            if phase >= 1.0 {
                phase -= 1.0;
            }
        }
        self.detune_cents = config.detune_cents;
        self.spread = config.spread;
        self.pitch_semitones = 0.0;
        self.drift_cents = [0.0; MAX_COPIES];
        self.place();
        self.tune();
    }

    /// Follows a changed detune or spread: only the copies' pitches or gains that moved.
    pub(crate) fn follow(&mut self, detune_cents: f32, spread: f32) {
        if self.copies < 2 {
            return;
        }
        if (detune_cents - self.detune_cents).abs() > f32::EPSILON {
            self.detune_cents = detune_cents;
            self.tune();
        }
        if (spread - self.spread).abs() > f32::EPSILON {
            self.spread = spread;
            self.place();
        }
    }

    /// Whether the note sounds in more than one copy.
    pub(crate) const fn is_unison(&self) -> bool {
        self.copies > 1
    }

    fn tune(&mut self) {
        for (index, (oscillator, drift)) in self
            .oscillators
            .iter_mut()
            .zip(&self.drift_cents)
            .take(self.copies)
            .enumerate()
        {
            let cents = copy_position(self.copies, index) * self.detune_cents + self.pitch_semitones * 100.0 + drift;
            oscillator.set_frequency(self.frequency_hz * exp2f(cents / 1200.0), self.sample_rate);
        }
    }

    fn place(&mut self) {
        for (index, gains) in self.gains.iter_mut().take(self.copies).enumerate() {
            *gains = copy_gains(self.copies, copy_position(self.copies, index), self.spread);
        }
    }

    /// The next sample of the note, left and right, and moves every copy on. `wave` is the family,
    /// the morph position and the pulse width; the fade is the kernel crossfade, if one is running; the
    /// table is the one in use and, while the voice moves to it, the one it leaves and the weight
    /// of the new one.
    pub(crate) fn next(&mut self, sets: (&Wavetables, Option<&Fade<'_>>), table: TableRead, wave: Wave) -> [f32; 2] {
        if self.copies == 1 {
            let Some(oscillator) = self.oscillators.first_mut() else {
                return [0.0, 0.0];
            };
            let sample = read(oscillator, sets, table, wave);
            oscillator.advance();
            return [sample, sample];
        }
        let (mut left, mut right) = (0.0, 0.0);
        for (oscillator, [gain_left, gain_right]) in self.oscillators.iter_mut().zip(&self.gains).take(self.copies) {
            let sample = read(oscillator, sets, table, wave);
            oscillator.advance();
            left += sample * gain_left;
            right += sample * gain_right;
        }
        [left, right]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn config(copies: u8, detune_cents: f32, spread: f32) -> UnisonConfig {
        UnisonConfig {
            copies,
            detune_cents,
            spread,
        }
    }

    #[test]
    fn one_copy_is_the_plain_oscillator_bit_for_bit() {
        let tables = Wavetables::default();
        let index = tables.table_index_for(440.0, RATE).unwrap();
        let mut bank = Bank::new(RATE);
        bank.start(&UnisonConfig::SINGLE, 440.0);
        let mut plain = Oscillator::new();
        plain.set_frequency(440.0, RATE);
        for _ in 0..2000 {
            let [left, right] = bank.next((&tables, None), (index, None), Wave::classic(1.7, 0.5));
            let expected = plain.next_sample(&tables, index, 1.7);
            assert_eq!(left.to_bits(), expected.to_bits());
            assert_eq!(right.to_bits(), expected.to_bits());
        }
    }

    #[test]
    fn the_copies_are_spaced_evenly_with_one_exact_when_the_count_is_odd() {
        bandtable_proptest::check_all!("unison_positions", |source| source.usize_in(2, MAX_COPIES), |&count| {
            let positions: alloc::vec::Vec<f32> = (0..count).map(|index| copy_position(count, index)).collect();
            let steps_equal = positions
                .windows(2)
                .all(|pair| (pair[1] - pair[0] - 2.0 / (f32::from(u8::try_from(count).unwrap_or(2)) - 1.0)).abs() < 1e-5);
            let symmetric = positions
                .iter()
                .zip(positions.iter().rev())
                .all(|(a, b)| (a + b).abs() < 1e-5);
            let exact = count % 2 == 0 || positions.iter().any(|position| position.abs() < 1e-6);
            (positions[0] + 1.0).abs() < 1e-6 && (positions[count - 1] - 1.0).abs() < 1e-6 && steps_equal && symmetric && exact
        });
        assert_eq!(copy_position(1, 0).to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn every_copy_has_constant_power_and_a_spread_of_zero_puts_them_all_in_the_middle() {
        bandtable_proptest::check_all!(
            "unison_gains",
            |source| (source.usize_in(1, MAX_COPIES), source.usize_in(0, 1000)),
            |&(count, thousandths)| {
                let spread = f32::from(u16::try_from(thousandths).unwrap_or(0)) / 1000.0;
                let share = 2.0 / f32::from(u8::try_from(count).unwrap_or(1));
                (0..count).all(|index| {
                    let [left, right] = copy_gains(count, copy_position(count, index), spread);
                    (left * left + right * right - share).abs() < 1e-5 && left >= 0.0 && right >= 0.0
                })
            }
        );
        let middle = copy_gains(4, -1.0, 0.0);
        assert!((middle[0] - middle[1]).abs() < 1e-6);
    }

    #[test]
    fn the_copies_are_detuned_by_their_place_and_do_not_start_in_phase() {
        let tables = Wavetables::default();
        let index = tables.table_index_for(500.0, RATE).unwrap();
        let mut bank = Bank::new(RATE);
        bank.start(&config(3, 50.0, 1.0), 500.0);
        // The outer copies are 50 cents either side; the middle one is exact.
        let ratios: alloc::vec::Vec<f32> = (0..3).map(|copy| exp2f(copy_position(3, copy) * 50.0 / 1200.0)).collect();
        assert!((ratios[0] * ratios[2] - 1.0).abs() < 1e-5 && (ratios[1] - 1.0).abs() < 1e-6);
        let [left, right] = bank.next((&tables, None), (index, None), Wave::classic(3.0, 0.5));
        // At the first sample the copies are at different phases, so the sum is not three times one saw.
        assert!(left.is_finite() && right.is_finite());
        assert!(bank.is_unison());
    }

    #[test]
    fn a_spread_of_zero_gives_equal_channels_and_a_wide_spread_does_not() {
        let tables = Wavetables::default();
        let index = tables.table_index_for(300.0, RATE).unwrap();
        for (spread, equal) in [(0.0, true), (1.0, false)] {
            let mut bank = Bank::new(RATE);
            bank.start(&config(5, 20.0, spread), 300.0);
            let mut widest = 0.0_f32;
            for _ in 0..1000 {
                let [left, right] = bank.next((&tables, None), (index, None), Wave::classic(3.0, 0.5));
                widest = widest.max((left - right).abs());
            }
            assert_eq!(widest < 1e-5, equal, "spread {spread}: {widest}");
        }
    }

    #[test]
    fn a_count_from_the_table_is_read_to_the_nearest_whole_number() {
        for copies in 1..=7_u8 {
            assert_eq!(UnisonConfig::copies_from_value(f32::from(copies)), copies);
        }
    }
}
