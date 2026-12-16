//! Equal loudness across the wavetable (plans/archive/synth-polish.md, P.3): the gain that gives a table the
//! loudness of the sine's table for the same pitch band, by ISO 532-1 ([`super::loudness`]).
//!
//! A table is heard at the notes it serves. Table `index` is used for the notes whose highest harmonic
//! fits under Nyquist and the next table's does not, so its *reference note* is the geometric middle of
//! that range at a reference rate of 48 kHz (the weighting changes little between 44.1 and 48 kHz).
//! Its harmonics at that note fall into one-third-octave bands, and the levels are taken at an assumed
//! listening level: a full-scale sine at 70 dB SPL. Loudness rises with gain, so the gain that reaches
//! a target is found by bisection in decibels. The gains are kept beside the tables (`levels.rs`).

use libm::{log, log2, log10, pow, sqrt};

use super::loudness::{BANDS, band_center_hz, loudness};
use super::tables::TABLE_COUNT;
use crate::cast::floor_index;

/// How far the saw's gain at middle C is below 1, dB. The default master gain is raised by this much,
/// so a saw at middle C plays at the level of an unleveled saw; the FM pair, which no table levels, is
/// lowered by as much, so its level does not depend on it. Pinned by a test of the builder.
pub(crate) const WAVETABLE_MAKE_UP_DB: f64 = 13.47;

/// The rate the reference notes are taken at.
const REFERENCE_RATE: f64 = 48_000.0;

/// The level of a full-scale sine, dB SPL: a moderate listening level.
const FULL_SCALE_SINE_DB: f64 = 70.0;

/// Below anything audible: the level of a band that holds no harmonic.
const SILENT_DB: f64 = -100.0;

/// The lowest and highest gain searched, dB. A formant frame played high keeps only the tails of its
/// humps and needs about 52 dB.
const GAIN_RANGE_DB: (f64, f64) = (-60.0, 80.0);

/// A table's power below this (−200 dB of full scale) is rounding, not sound: a sync frame's table that
/// holds none of its harmonics is about −320 dB, the quietest real table (a formant's tails) about −60.
const ROUNDING_POWER: f64 = 1.0e-20;

/// Steps of the bisection: the 140 dB range halved to about a hundred-thousandth of a decibel.
const BISECTIONS: u32 = 24;

/// The most secant steps toward the gain of the target before the bisection; and the step, dB, below
/// which the secant stops, which is also the least distance from its last guess at which the gain is
/// measured on either side (a tenth of the bisection's resolution).
const SECANT_STEPS: u32 = 6;
const MARGIN_DB: f64 = 1.0e-6;

/// The ratio of neighboring rungs of the harmonic ladder, a third of an octave.
const LADDER_STEP: f64 = 1.259_921_049_894_873_2;

/// The reference note of each table on `ladder`, Hz: the geometric middle of the notes whose highest
/// harmonic fits table `index` and not the next (the last table's next is a third of an octave above
/// it, as on the ladder). They fall strictly with the index: only pairs of rungs are equal.
pub(super) fn reference_notes_hz(ladder: &[u16; TABLE_COUNT]) -> [f64; TABLE_COUNT] {
    let [.., last] = *ladder;
    let next_highest = ladder
        .iter()
        .skip(1)
        .map(|next| f64::from(*next))
        .chain([f64::from(last) * LADDER_STEP]);
    let mut notes = [0.0; TABLE_COUNT];
    for ((note, highest), next) in notes.iter_mut().zip(ladder).zip(next_highest) {
        *note = REFERENCE_RATE / 2.0 / sqrt(f64::from(*highest) * next);
    }
    notes
}

/// The power in each one-third-octave band of a table at `note_hz`, at unit gain: harmonic `h` has
/// power `power(h)` (half its amplitude squared, the table's peak taken as full scale).
fn band_powers(power: impl Fn(u16) -> f64, highest: u16, note_hz: f64) -> [f64; BANDS] {
    let mut bands = [0.0; BANDS];
    let lowest_band_hz = band_center_hz(0.0);
    for harmonic in 1..=highest {
        // A harmonic of no power (most of a sine's, half a square's) would add nothing: skip its `log10`.
        let power = power(harmonic);
        if power <= 0.0 {
            continue;
        }
        let position = 10.0 * log10(f64::from(harmonic) * note_hz / lowest_band_hz);
        if !(-0.5..27.5).contains(&position) {
            continue;
        }
        if let Some(band) = bands.get_mut(floor_index(position + 0.5)) {
            *band += power;
        }
    }
    bands
}

/// Each band's level at unit gain, dB SPL, or `None` for a band of no power.
fn unit_levels(bands: &[f64; BANDS]) -> [Option<f64>; BANDS] {
    // A full-scale sine has power one half.
    bands.map(|power| (power > 0.0).then(|| FULL_SCALE_SINE_DB + 10.0 * log10(2.0 * power)))
}

/// The loudness, in sones, of a table with these levels at unit gain (`unit_levels`) at `gain_db`.
fn loudness_at(levels: &[Option<f64>; BANDS], gain_db: f64) -> f64 {
    loudness(&levels.map(|level| level.map_or(SILENT_DB, |level| level + gain_db)))
}

/// What a search has learned of a table's loudness against the target: the highest gain measured below
/// it and the lowest measured at or above it, dB.
struct Known<'a> {
    levels: &'a [Option<f64>; BANDS],
    target: f64,
    below: f64,
    above: f64,
}

impl Known<'_> {
    /// The loudness at `gain_db`, learning which side of the target that gain is on.
    fn measure(&mut self, gain_db: f64) -> f64 {
        let loudness = loudness_at(self.levels, gain_db);
        self.learn(gain_db, loudness);
        loudness
    }

    /// Learns which side of the target `gain_db` is on, its loudness being `loudness`.
    fn learn(&mut self, gain_db: f64, loudness: f64) {
        if loudness < self.target {
            self.below = self.below.max(gain_db);
        } else {
            self.above = self.above.min(gain_db);
        }
    }

    /// Whether the loudness at `gain_db` is below the target: known without measuring it if a gain at
    /// least as high was below, or one at most as high was not, since loudness rises with gain.
    fn is_below(&mut self, gain_db: f64) -> bool {
        if gain_db <= self.below {
            return true;
        }
        if gain_db >= self.above {
            return false;
        }
        self.measure(gain_db) < self.target
    }

    /// Measures close to the gain of the target on both sides of it, by the secant on the logarithm of
    /// the loudness (nearly straight in gain: loudness doubles about every 10 dB), starting from
    /// `at_unit`, the loudness at unit gain. Each step's size bounds the next guess's error, as the
    /// secant converges faster than linearly, so the last guess is measured that far to either side.
    fn close_in(&mut self, at_unit: f64) {
        self.learn(0.0, at_unit);
        let (mut last, mut guess) = ((0.0, at_unit), 10.0 * log2(self.target / at_unit));
        let mut step = f64::INFINITY;
        for _ in 0..SECANT_STEPS {
            if !guess.is_finite() {
                return;
            }
            let loudness = self.measure(guess);
            let next = guess + (log(self.target) - log(loudness)) * (guess - last.0) / (log(loudness) - log(last.1));
            (last, step, guess) = ((guess, loudness), next - guess, next.clamp(GAIN_RANGE_DB.0, GAIN_RANGE_DB.1));
            if step.abs() < MARGIN_DB {
                break;
            }
        }
        if guess.is_finite() && step.is_finite() {
            let margin = step.abs().max(MARGIN_DB);
            self.measure(guess - margin);
            self.measure(guess + margin);
        }
    }
}

/// The gain, dB, that gives a table with these levels at unit gain (`unit_levels`) the loudness `target`
/// (sones), as bisection finds it, the loudness at unit gain being `at_unit`.
///
/// The result is the bisection's to the last bit, but most of its midpoints are not measured. The computed loudness never
/// falls as the gain rises (a test compares the two searches bit for bit), so a gain measured below the target decides every
/// midpoint under it, and one measured at or above it every midpoint over it. The secant ([`Known::close_in`]) measures on
/// both sides close to the root first, which leaves only the last few midpoints to measure: about 6 measurements in place of
/// 24 (plans/property-search.md, G.4).
fn gain_for(levels: &[Option<f64>; BANDS], target: f64, at_unit: f64) -> f64 {
    let mut known = Known {
        levels,
        target,
        below: f64::NEG_INFINITY,
        above: f64::INFINITY,
    };
    known.close_in(at_unit);
    let (mut low, mut high) = GAIN_RANGE_DB;
    for _ in 0..BISECTIONS {
        let middle = f64::midpoint(low, high);
        if known.is_below(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    f64::midpoint(low, high)
}

/// The factor that gives a table the loudness of a full-scale sine at its reference note `note_hz`.
/// The table's harmonic `h` has power `power(h)`, its highest is `highest` and its largest sample is
/// `peak`, all as it stands; the factor never takes it past a peak of 1.
pub(super) fn table_gain(power: impl Fn(u16) -> f64, (highest, note_hz): (u16, f64), peak: f64) -> f64 {
    let sine = |harmonic| if harmonic == 1 { 0.5 } else { 0.0 };
    let target = loudness_at(&unit_levels(&band_powers(sine, highest, note_hz)), 0.0);
    // A table played above the model's highest band (12.5 kHz) has nothing to match: it keeps its level.
    if target <= 0.0 {
        return 1.0;
    }
    let bands = band_powers(power, highest, note_hz);
    // A table of only rounding (a sync frame at a whole ratio, its harmonics all past the table) has
    // nothing to match, and a table already at the target (the sine's own) keeps its level exactly,
    // not to the search's resolution.
    if bands.iter().sum::<f64>() < ROUNDING_POWER {
        return 1.0;
    }
    let levels = unit_levels(&bands);
    let at_unit = loudness_at(&levels, 0.0);
    if at_unit.to_bits() == target.to_bits() {
        return 1.0;
    }
    let gain = pow(10.0, gain_for(&levels, target, at_unit) / 20.0);
    if peak > 0.0 { gain.min(1.0 / peak) } else { gain }
}

#[cfg(test)]
mod tests {
    use super::super::tables::harmonic_ladder;
    use super::*;

    /// The power of harmonic `h` of a saw scaled to a peak of about one (its series peaks near π/2).
    fn saw(harmonic: u16) -> f64 {
        let amplitude = 2.0 / core::f64::consts::PI / f64::from(harmonic);
        amplitude * amplitude / 2.0
    }

    #[test]
    fn a_sine_keeps_its_level_exactly_and_a_saw_comes_down() {
        let ladder = harmonic_ladder();
        for (highest, note) in ladder.into_iter().zip(reference_notes_hz(&ladder)) {
            let sine = table_gain(|h| if h == 1 { 0.5 } else { 0.0 }, (highest, note), 1.0);
            assert_eq!(sine.to_bits(), 1.0_f64.to_bits(), "{highest}");
            // With a few harmonics a saw is near a sine, and a table played that high may not reach it.
            if highest >= 8 {
                let gain = table_gain(saw, (highest, note), 1.0);
                assert!(gain < 0.7, "{highest}: {gain}");
            }
        }
    }

    /// The plain bisection, measuring every midpoint.
    fn bisection(levels: &[Option<f64>; BANDS], target: f64) -> f64 {
        let (mut low, mut high) = GAIN_RANGE_DB;
        for _ in 0..BISECTIONS {
            let middle = f64::midpoint(low, high);
            if loudness_at(levels, middle) < target {
                low = middle;
            } else {
                high = middle;
            }
        }
        f64::midpoint(low, high)
    }

    #[test]
    fn the_search_finds_the_gain_of_the_plain_bisection_bit_for_bit() {
        bandtable_proptest::check!(
            "leveling_search_is_the_bisection",
            |source| {
                // A band from 20 to 120 dB, or (one in six) silent; the target is the loudness at a gain.
                let levels: [Option<f64>; BANDS] = core::array::from_fn(|_| {
                    let tenths = u16::try_from(source.below(1201)).unwrap();
                    (tenths > 200).then(|| f64::from(tenths) / 10.0)
                });
                (levels, f64::from(source.i32_in(-500, 700)) / 10.0)
            },
            |(levels, gain)| {
                let target = loudness_at(levels, *gain);
                target <= 0.0
                    || gain_for(levels, target, loudness_at(levels, 0.0)).to_bits() == bisection(levels, target).to_bits()
            }
        );
    }

    #[test]
    fn the_reference_notes_fall_strictly_from_nyquist() {
        let notes = reference_notes_hz(&harmonic_ladder());
        assert!((notes[0] - 24_000.0).abs() < 1e-9);
        assert!(notes.windows(2).all(|pair| pair[1] < pair[0]), "{notes:?}");
    }

    #[test]
    fn no_gain_takes_a_table_above_a_peak_of_one() {
        bandtable_proptest::check!(
            "leveling_never_above_one",
            |source| {
                let highest = u16::try_from(source.usize_in(1, 512)).unwrap();
                let tilt = f64::from(u8::try_from(source.below(30)).unwrap()) / 10.0;
                let peak = f64::from(u16::try_from(source.usize_in(1, 1000)).unwrap()) / 1000.0;
                (highest, tilt, peak)
            },
            |(highest, tilt, peak)| {
                let power = |h: u16| pow(f64::from(h), -tilt) * 0.01;
                let note = REFERENCE_RATE / 2.0 / (f64::from(*highest) * sqrt(LADDER_STEP));
                let gain = table_gain(power, (*highest, note), *peak);
                gain > 0.0 && gain * peak <= 1.0 + 1.0e-12
            }
        );
    }
}
