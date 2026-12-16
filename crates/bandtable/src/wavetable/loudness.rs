//! The loudness of a steady sound, in sones, by the method of ISO 532-1:2017 for stationary sounds
//! (Zwicker's method, DIN 45631; Zwicker & Fastl, *Psychoacoustics*, ch. 8), for a free sound field.
//!
//! The input is the sound's level in each of the 28 one-third-octave bands from 25 Hz to 12.5 kHz,
//! in dB SPL. The levels of the lowest eleven bands are corrected by the equal-loudness contours and
//! gathered into the first three critical bands; each of the twenty critical bands then gets a core
//! loudness from its level above the threshold of hearing; and the specific loudness pattern is
//! integrated over the critical-band rate with the masking slopes that spread each band upward. The
//! slopes are what makes a sound spread over many bands louder than the same energy in one, which an
//! energy meter misses (plans/archive/synth-polish.md, P.3).
//!
//! The constants are the standard's (its annex A), as published with Zwicker's original program and
//! in open implementations such as `MoSQITo` (Apache-2.0). The integration follows the original
//! program's loop.

use libm::{log10, pow};

/// One-third-octave bands, 25 Hz to 12.5 kHz.
pub(super) const BANDS: usize = 28;

/// The index of the 1 kHz band.
const ONE_KHZ_BAND: f64 = 16.0;

/// Ranges of one-third-octave levels for the correction at low frequencies (dB).
const RAP: [f64; 8] = [45.0, 55.0, 65.0, 71.0, 80.0, 90.0, 100.0, 120.0];

/// The ranges of `RAP` but the last, which takes every level above them.
const LOWER_RANGES: usize = RAP.len() - 1;

/// Reduction of the levels of the lowest eleven bands by the equal-loudness contours (dB): one row per
/// band, one column per range of `RAP` (the standard's table, transposed).
const DLL: [[f64; 8]; 11] = [
    [-32.0, -29.0, -27.0, -25.0, -23.0, -20.0, -18.0, -15.0],
    [-24.0, -22.0, -19.0, -17.0, -16.0, -14.0, -12.0, -10.0],
    [-16.0, -15.0, -14.0, -12.0, -11.0, -10.0, -9.0, -8.0],
    [-10.0, -10.0, -9.0, -9.0, -7.0, -6.0, -6.0, -4.0],
    [-5.0, -4.0, -4.0, -3.0, -3.0, -3.0, -2.0, -2.0],
    [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [-7.0, -7.0, -6.0, -5.0, -4.0, -4.0, -3.0, -3.0],
    [-3.0, -2.0, -2.0, -2.0, -1.0, -1.0, -1.0, -1.0],
    [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    [-2.0, -2.0, -2.0, -2.0, -1.0, -1.0, -1.0, -1.0],
    [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
];

/// Critical-band level at the threshold of hearing (dB).
const LTQ: [f64; 20] = [
    30.0, 18.0, 12.0, 8.0, 7.0, 6.0, 5.0, 4.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0,
];

/// The factor of each critical band's core loudness, `0.0635 · 10^(0.025 · LTQ)`, as `libm` computes it
/// (pinned bit for bit by a test): a constant, which cost a `pow` for each band at every step of the
/// leveling's bisection when computed (plans/property-search.md, G.4).
const BASE: [f64; 20] = [
    0.357_086_741_495_871_7,
    0.178_967_316_135_292_82,
    0.126_699_157_000_523_87,
    0.100_640_717_721_280_72,
    0.095_010_964_161_996_53,
    0.089_696_134_083_544_9,
    0.084_678_610_942_371_07,
    0.079_941_763_648_929_62,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
    0.075_469_891_442_250_68,
];

/// Correction of levels by the transmission through the outer ear, free field (dB).
const A0: [f64; 20] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.5, -1.6, -3.2, -5.4, -5.6, -4.0, -1.5, 2.0, 5.0, 12.0,
];

/// Adaptation of one-third-octave levels to the corresponding critical-band levels (dB).
const DCB: [f64; 20] = [
    -0.25, -0.6, -0.8, -0.8, -0.5, 0.0, 0.5, 1.1, 1.5, 1.7, 1.8, 1.8, 1.7, 1.6, 1.4, 1.2, 0.8, 0.5, 0.0, -0.5,
];

/// Upper limits of the approximated critical bands (Bark).
const ZUP: [f64; 21] = [
    0.9, 1.8, 2.8, 3.5, 4.4, 5.4, 6.6, 7.9, 9.2, 10.6, 12.3, 13.8, 15.2, 16.7, 18.1, 19.3, 20.6, 21.8, 22.7, 23.6, 24.0,
];

/// Ranges of specific loudness that set the steepness of the upper slopes (sone/Bark).
const RNS: [f64; 18] = [
    21.5, 18.0, 15.1, 11.5, 9.0, 6.1, 4.4, 3.1, 2.13, 1.36, 0.82, 0.42, 0.30, 0.22, 0.15, 0.10, 0.035, 0.0,
];

/// The last range of `RNS`, which the falling slope never leaves.
const LAST_RANGE: usize = RNS.len() - 1;

/// The end of range `range` of `RNS` and its row of `USL`: past the last range, the last.
fn slope_range(range: usize) -> (f64, &'static [f64; 8]) {
    let ([.., last_end], [.., last_row]) = (RNS, &USL);
    (
        RNS.get(range).copied().unwrap_or(last_end),
        USL.get(range).unwrap_or(last_row),
    )
}

/// The most integration steps one critical band can take: one per range of `RNS`, one to its core
/// loudness and one to its top.
const STEPS: usize = RNS.len() + 2;

/// Steepness of the upper slopes for each range of `RNS` and the first eight critical bands (the rest
/// take the eighth's).
const USL: [[f64; 8]; 18] = [
    [13.0, 8.2, 6.3, 5.5, 5.5, 5.5, 5.5, 5.5],
    [9.0, 7.5, 6.0, 5.1, 4.5, 4.5, 4.5, 4.5],
    [7.8, 6.7, 5.6, 4.9, 4.4, 3.9, 3.9, 3.9],
    [6.2, 5.4, 4.6, 4.0, 3.5, 3.2, 3.2, 3.2],
    [4.5, 3.8, 3.6, 3.2, 2.9, 2.7, 2.7, 2.7],
    [3.7, 3.0, 2.8, 2.35, 2.2, 2.2, 2.2, 2.2],
    [2.9, 2.3, 2.1, 1.9, 1.8, 1.7, 1.7, 1.7],
    [2.4, 1.7, 1.5, 1.35, 1.3, 1.3, 1.3, 1.3],
    [1.95, 1.45, 1.3, 1.15, 1.1, 1.1, 1.1, 1.1],
    [1.5, 1.2, 0.94, 0.86, 0.82, 0.82, 0.82, 0.82],
    [0.72, 0.67, 0.64, 0.63, 0.62, 0.62, 0.62, 0.62],
    [0.59, 0.53, 0.51, 0.50, 0.42, 0.42, 0.42, 0.42],
    [0.40, 0.33, 0.26, 0.24, 0.24, 0.22, 0.22, 0.22],
    [0.27, 0.21, 0.20, 0.18, 0.17, 0.17, 0.17, 0.17],
    [0.16, 0.15, 0.14, 0.12, 0.11, 0.11, 0.11, 0.11],
    [0.12, 0.11, 0.10, 0.08, 0.08, 0.08, 0.08, 0.08],
    [0.09, 0.08, 0.07, 0.06, 0.06, 0.06, 0.06, 0.05],
    [0.06, 0.05, 0.03, 0.02, 0.02, 0.02, 0.02, 0.02],
];

/// The centre frequency of one-third-octave band `band` (0 is 25 Hz), on the base-ten series of
/// ISO 266: `1000 · 10^((band − 16)/10)` Hz.
pub(super) fn band_center_hz(band: f64) -> f64 {
    1000.0 * pow(10.0, (band - ONE_KHZ_BAND) / 10.0)
}

/// The loudness in sones of a steady sound with these one-third-octave levels (dB SPL, 25 Hz up).
pub(super) fn loudness(levels: &[f64; BANDS]) -> f64 {
    integrate(&core_loudness(levels))
}

/// The core loudness of each of the twenty critical bands, and a twenty-first of nothing.
fn core_loudness(levels: &[f64; BANDS]) -> [f64; 21] {
    let low = low_critical_bands(levels);
    let critical_levels = low.iter().chain(levels.iter().skip(11));
    let mut core = [0.0; 21];
    let constants = LTQ.iter().zip(A0).zip(DCB).zip(BASE);
    for (slot, (level, (((ltq, a0), dcb), base))) in core.iter_mut().zip(critical_levels.zip(constants)) {
        let level = level - a0;
        if level <= *ltq {
            continue;
        }
        let excess = pow(10.0, (level - dcb - ltq) / 10.0);
        *slot = (base * (pow(0.75 + 0.25 * excess, 0.25) - 1.0)).max(0.0);
    }
    if let Some(first) = core.first_mut() {
        // The lowest critical band's correction (ISO 532-1, 5.3).
        let correction = 0.4 + 0.32 * pow(*first, 0.2);
        if correction <= 1.0 {
            *first *= correction;
        }
    }
    core
}

/// The levels of the first three critical bands, from the lowest eleven one-third-octave bands
/// corrected by the equal-loudness contours: bands 0–5, 6–8 and 9–10 (dB).
fn low_critical_bands(levels: &[f64; BANDS]) -> [f64; 3] {
    let mut intensities = [0.0; 11];
    for ((slot, level), reductions) in intensities.iter_mut().zip(levels).zip(&DLL) {
        // The first range the level does not exceed, or the last.
        let [.., loudest] = *reductions;
        let reduction = RAP
            .iter()
            .zip(reductions)
            .take(LOWER_RANGES)
            .find(|&(rap, reduction)| *level <= rap - reduction)
            .map_or(loudest, |(_, reduction)| *reduction);
        *slot = pow(10.0, (level + reduction) / 10.0);
    }
    let gathered = |from: usize, to: usize| -> f64 {
        let sum: f64 = intensities.iter().take(to).skip(from).sum();
        10.0 * log10(sum)
    };
    [gathered(0, 6), gathered(6, 9), gathered(9, 11)]
}

/// The total loudness: the specific loudness pattern integrated over the critical-band rate, each
/// band's core loudness held over its width and falling above it along the upper masking slope.
fn integrate(core: &[f64; 21]) -> f64 {
    let mut slope = Slope::default();
    for (band, (band_core, upper)) in core.iter().zip(ZUP).enumerate() {
        slope.cover(*band_core, (upper + 0.0001, band.saturating_sub(1).min(7)));
    }
    slope.total
}

/// Where the integration has come to: the loudness so far, and the pattern's last point and range.
#[derive(Debug, Default)]
struct Slope {
    total: f64,
    /// The critical-band rate reached (Bark) and the specific loudness there.
    rate: f64,
    specific: f64,
    /// The range of `RNS` the falling slope is in.
    range: usize,
}

impl Slope {
    /// Integrates one critical band, of core loudness `core`, up to `upper` Bark; `column` picks the
    /// steepness of the slopes that start in it. Each step reaches the band's top, its core loudness
    /// (after which the next step holds to the top) or the end of one range of `RNS`, so a band takes
    /// at most `STEPS`.
    fn cover(&mut self, core: f64, (upper, column): (f64, usize)) {
        for _ in 0..STEPS {
            if self.rate >= upper {
                return;
            }
            let (rate, specific) = if self.specific > core {
                self.fall(core, (upper, column))
            } else {
                self.hold(core, upper)
            };
            if RNS.get(self.range).is_some_and(|range| specific.to_bits() == range.to_bits()) {
                self.range = self.range.saturating_add(1).min(LAST_RANGE);
            }
            self.rate = rate;
            self.specific = specific;
        }
    }

    /// A band at least as loud as the pattern so far: the pattern rises to it and holds to the band's top.
    fn hold(&mut self, core: f64, upper: f64) -> (f64, f64) {
        if self.specific < core {
            // `RNS` ends at 0 and `core` is above the pattern, so above 0: some range is below it.
            self.range = RNS.iter().position(|range| *range < core).unwrap_or(LAST_RANGE);
        }
        self.total += core * (upper - self.rate);
        (upper, core)
    }

    /// A band quieter than the pattern so far: the pattern falls along the slope of its range, to the
    /// range's end, the band's core loudness or the band's top, whichever comes first.
    fn fall(&mut self, core: f64, (upper, column): (f64, usize)) -> (f64, f64) {
        let (limit, row) = slope_range(self.range);
        let [.., eighth] = *row;
        let steepness = row.get(column).copied().unwrap_or(eighth);
        let mut to = limit.max(core);
        let mut width = (self.specific - to) / steepness;
        if self.rate + width > upper {
            width = upper - self.rate;
            to = self.specific - width * steepness;
        }
        self.total += width * (self.specific + to) / 2.0;
        (self.rate + width, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Levels of nothing but a tone of `level` dB SPL in band `band`.
    fn tone(band: usize, level: f64) -> [f64; BANDS] {
        let mut levels = [-100.0; BANDS];
        levels[band] = level;
        levels
    }

    #[test]
    fn each_base_is_the_standard_s_formula_bit_for_bit() {
        for (base, ltq) in BASE.iter().zip(LTQ) {
            assert_eq!(base.to_bits(), (0.0635 * pow(10.0, 0.025 * ltq)).to_bits(), "{ltq}");
        }
    }

    #[test]
    fn the_standard_s_test_signal_1_has_its_published_loudness() {
        // ISO 532-1:2017, annex B.2: a free-field spectrum of 83.296 sone.
        let levels = [
            -60.0, -60.0, 78.0, 79.0, 89.0, 72.0, 80.0, 89.0, 75.0, 87.0, 85.0, 79.0, 86.0, 80.0, 71.0, 70.0, 72.0, 71.0,
            72.0, 74.0, 69.0, 65.0, 67.0, 77.0, 68.0, 58.0, 45.0, 30.0,
        ];
        let sones = loudness(&levels);
        assert!((sones - 83.296).abs() < 0.001, "{sones}");
    }

    #[test]
    fn a_1_khz_tone_is_one_sone_at_40_db_and_doubles_every_10_db_above() {
        let at = |level| loudness(&tone(16, level));
        // One sone is defined as a 1 kHz tone at 40 phon; Zwicker's method, with the tone in one band and
        // none leaking into its neighbors, gives 0.93.
        assert!((at(40.0) - 1.0).abs() < 0.1, "{}", at(40.0));
        // ISO 532-1's test signal 3, 1 kHz at 60 dB, is 4.019 sone through the standard's filter bank, which
        // also puts some of the tone in the neighboring bands; alone in its band it is a little less.
        assert!((3.3..4.1).contains(&at(60.0)), "{}", at(60.0));
        for level in [50.0, 60.0, 70.0, 80.0] {
            let ratio = at(level + 10.0) / at(level);
            assert!((1.8..2.1).contains(&ratio), "{level}: {ratio}");
        }
    }

    #[test]
    fn silence_has_no_loudness_and_more_level_is_never_quieter() {
        assert!(loudness(&[-100.0; BANDS]) < 1.0e-9);
        bandtable_proptest::check!(
            "loudness_rises_with_level",
            |source| {
                let levels: [f64; BANDS] = core::array::from_fn(|_| f64::from(u8::try_from(source.below(100)).unwrap()));
                (levels, source.usize_in(0, BANDS - 1), source.usize_in(1, 10))
            },
            |(levels, band, rise)| {
                let mut louder = *levels;
                louder[*band] += f64::from(u32::try_from(*rise).unwrap());
                loudness(&louder) >= loudness(levels) - 1.0e-9
            }
        );
    }

    #[test]
    fn energy_spread_over_many_bands_is_louder_than_the_same_energy_in_one() {
        // A 1 kHz tone at 70 dB against ten tones of 60 dB each (the same power) an octave or more apart.
        let one = loudness(&tone(16, 70.0));
        let mut spread = [-100.0; BANDS];
        for band in (5..BANDS).step_by(2).take(10) {
            spread[band] = 60.0;
        }
        assert!(loudness(&spread) > 1.5 * one, "{} {one}", loudness(&spread));
        assert!((band_center_hz(16.0) - 1000.0).abs() < 1e-9 && (band_center_hz(0.0) - 25.118_864).abs() < 1e-5);
    }
}
