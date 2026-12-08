//! Equal loudness across the wavetable (plans/archive/synth-polish.md, P.3): the gain that gives a table the
//! loudness of the sine's table for the same pitch band, by ISO 532-1 ([`super::loudness`]).
//!
//! A table is heard at the notes it serves. Table `index` is used for the notes whose highest harmonic
//! fits under Nyquist and the next table's does not, so its *reference note* is the geometric middle of
//! that range at a reference rate of 48 kHz (the weighting changes little between 44.1 and 48 kHz).
//! Its harmonics at that note fall into one-third-octave bands, and the levels are taken at an assumed
//! listening level: a full-scale sine at 70 dB SPL. Loudness rises with gain, so the gain that reaches
//! a target is found by bisection in decibels. The gains are kept beside the tables (`levels.rs`).

use libm::{log10, pow, sqrt};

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
    for harmonic in 1..=highest {
        let position = 10.0 * log10(f64::from(harmonic) * note_hz / band_center_hz(0.0));
        if !(-0.5..27.5).contains(&position) {
            continue;
        }
        if let Some(band) = bands.get_mut(floor_index(position + 0.5)) {
            *band += power(harmonic);
        }
    }
    bands
}

/// The loudness, in sones, of a table with these band powers at `gain_db`.
fn loudness_at(bands: &[f64; BANDS], gain_db: f64) -> f64 {
    // A full-scale sine has power one half.
    let levels = bands.map(|power| {
        if power > 0.0 {
            FULL_SCALE_SINE_DB + 10.0 * log10(2.0 * power) + gain_db
        } else {
            SILENT_DB
        }
    });
    loudness(&levels)
}

/// The gain, dB, that gives a table with these band powers the loudness `target` (sones).
fn gain_for(bands: &[f64; BANDS], target: f64) -> f64 {
    let (mut low, mut high) = GAIN_RANGE_DB;
    for _ in 0..BISECTIONS {
        let middle = f64::midpoint(low, high);
        if loudness_at(bands, middle) < target {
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
    let target = loudness_at(&band_powers(sine, highest, note_hz), 0.0);
    // A table played above the model's highest band (12.5 kHz) has nothing to match: it keeps its level.
    if target <= 0.0 {
        return 1.0;
    }
    let bands = band_powers(power, highest, note_hz);
    // A table of only rounding (a sync frame at a whole ratio, its harmonics all past the table) has
    // nothing to match, and a table already at the target (the sine's own) keeps its level exactly,
    // not to the search's resolution.
    if bands.iter().sum::<f64>() < ROUNDING_POWER || loudness_at(&bands, 0.0).to_bits() == target.to_bits() {
        return 1.0;
    }
    let gain = pow(10.0, gain_for(&bands, target) / 20.0);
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

    #[test]
    fn the_reference_notes_fall_strictly_from_nyquist() {
        let notes = reference_notes_hz(&harmonic_ladder());
        assert!((notes[0] - 24_000.0).abs() < 1e-9);
        assert!(notes.windows(2).all(|pair| pair[1] < pair[0]), "{notes:?}");
    }

    #[test]
    fn no_gain_takes_a_table_above_a_peak_of_one() {
        mt_proptest::check!(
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
