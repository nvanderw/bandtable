//! Wave families: sets of frames, each a spectrum, that the wavetable position sweeps through
//! (plans/archive/synth-sounds.md, S.6).
//!
//! A frame is built like a classic shape (`synthesis.rs`): one table for each rung of the harmonic
//! ladder, from the spectrum's coefficients for harmonics up to that table's highest, weighted by
//! the kernel. The morph's range of 0 to 3 is spread over a family's frames, and two neighbors are
//! crossfaded, as the classic shapes are. A coefficient is a pair, the amplitudes of the sine and of
//! the cosine of the harmonic, so a spectrum may have phases of its own.
//!
//! - **Classic**: sine, triangle, square, saw.
//! - **Sync**: a saw whose slave oscillator, at a ratio of 1 to 8 times the master's, is reset at
//!   every cycle of the master: the tearing edge of hard sync. Its Fourier series is in closed form
//!   below, so the table is band-limited by construction, which live sync is not.
//! - **Formant**: harmonics weighted by humps fixed in *harmonic number*, so the color moves with the
//!   pitch like a vowel stretched with it. (Humps fixed in hertz are a filter bank, the instruments
//!   track's.)
//! - **Tilt**: spectra falling by a fixed number of decibels per octave, from −12 to −2. (The plan
//!   went to +3, but a flat or rising spectrum is a pulse train whose peak dwarfs each harmonic, and
//!   the linear interpolation of a 4,096-sample table puts its images only 76 dB below the
//!   harmonics at +1 and 85 at 0, short of the −80 dB the alias test asks for; at −2 it is −87.)

use core::f64::consts::PI;

use libm::{cos, exp, pow, sin};

use super::tables::Shape;
use crate::cast::index_to_f64;

/// How many frames the sync family has: the ratio goes from 1 to 8 in steps of one half.
const SYNC_FRAMES: usize = 15;
/// The ratio step between neighboring sync frames.
const SYNC_STEP: f64 = 0.5;
/// How many frames the formant family has.
const FORMANT_FRAMES: usize = 8;
/// How many frames the tilt family has.
const TILT_FRAMES: usize = 8;
/// The steepest tilt, in decibels per octave, and how far the frames go from it.
const TILT_START_DB: f64 = -12.0;
const TILT_RANGE_DB: f64 = 10.0;
/// The decibels per octave of an amplitude falling as one over the harmonic.
const DB_PER_OCTAVE_OF_ONE_OVER_H: f64 = 6.020_599_913_279_624;

/// One hump of a formant frame: its center and width in harmonic numbers, and its gain.
type Hump = (f64, f64, f64);

/// The humps of each formant frame: the vowel opens from a dark "oo" toward a bright "ee" as the
/// frame goes up.
const HUMPS: [[Hump; 3]; FORMANT_FRAMES] = [
    [(2.0, 0.8, 1.0), (4.0, 1.4, 0.55), (9.0, 3.0, 0.3)],
    [(3.0, 1.0, 1.0), (6.0, 2.0, 0.55), (12.0, 4.0, 0.3)],
    [(4.0, 1.4, 1.0), (8.0, 2.8, 0.55), (16.0, 5.0, 0.3)],
    [(5.0, 1.8, 1.0), (10.0, 3.5, 0.55), (20.0, 6.0, 0.3)],
    [(6.0, 2.2, 1.0), (13.0, 4.5, 0.55), (26.0, 8.0, 0.3)],
    [(8.0, 2.8, 1.0), (16.0, 5.5, 0.55), (32.0, 10.0, 0.3)],
    [(10.0, 3.5, 1.0), (22.0, 7.5, 0.55), (40.0, 13.0, 0.3)],
    [(12.0, 4.2, 1.0), (28.0, 9.5, 0.55), (50.0, 16.0, 0.3)],
];

/// A family of wave frames.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WaveFamily {
    /// Sine, triangle, square and saw.
    #[default]
    Classic,
    /// A hard-synced saw, at ratios 1 to 8.
    Sync,
    /// Vowel-like humps in the harmonics.
    Formant,
    /// Spectra from −12 to −2 dB per octave.
    Tilt,
}

impl WaveFamily {
    /// Every family, in the order of the patch table's choice.
    pub const ALL: [Self; 4] = [Self::Classic, Self::Sync, Self::Formant, Self::Tilt];

    /// The families built on demand: every one but the classic shapes.
    pub const EXTRA: [Self; 3] = [Self::Sync, Self::Formant, Self::Tilt];

    /// The family a patch-table value names, read to the nearest whole number.
    #[must_use]
    pub const fn from_value(value: f32) -> Self {
        if value < 0.5 {
            Self::Classic
        } else if value < 1.5 {
            Self::Sync
        } else if value < 2.5 {
            Self::Formant
        } else {
            Self::Tilt
        }
    }

    /// Its value in the patch table.
    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::Classic => 0.0,
            Self::Sync => 1.0,
            Self::Formant => 2.0,
            Self::Tilt => 3.0,
        }
    }

    /// Which of the on-demand families this is, if it is one.
    pub(crate) const fn extra_index(self) -> Option<usize> {
        match self {
            Self::Classic => None,
            Self::Sync => Some(0),
            Self::Formant => Some(1),
            Self::Tilt => Some(2),
        }
    }

    /// How many frames the family has.
    #[must_use]
    pub const fn frames(self) -> usize {
        match self {
            Self::Classic => Shape::ALL.len(),
            Self::Sync => SYNC_FRAMES,
            Self::Formant => FORMANT_FRAMES,
            Self::Tilt => TILT_FRAMES,
        }
    }

    /// The sine and cosine amplitudes of harmonic `harmonic` in frame `frame`, before the kernel's
    /// weight and the normalization of the frame.
    pub(super) fn coefficient(self, frame: usize, harmonic: u16) -> (f64, f64) {
        match self {
            Self::Classic => (Shape::ALL.get(frame).map_or(0.0, |shape| shape.amplitude(harmonic)), 0.0),
            Self::Sync => sync_coefficient(sync_ratio(frame), harmonic),
            Self::Formant => (formant_amplitude(frame, harmonic), 0.0),
            Self::Tilt => (tilt_amplitude(frame, harmonic), 0.0),
        }
    }
}

/// The slave-to-master ratio of sync frame `frame`.
pub(super) fn sync_ratio(frame: usize) -> f64 {
    1.0 + SYNC_STEP * index_to_f64(frame)
}

/// The sine and cosine amplitudes of harmonic `harmonic` of the waveform `2·frac(r·t) − 1` over one
/// cycle `t` in `[0, 1)`: a ramp that rises `r` times and falls back at the cycle's end.
///
/// The ramp is a straight line `a·t + b` on each of its pieces (`a = 2r`, `b = −2j − 1` on the
/// `j`-th), and `∫ (a·t + b)·e^{−iωt} dt = e^{−iωt}·((a·t + b)·i/ω + a/ω²)`. With `X` the sum over the
/// pieces of that at their ends, `x(t) = Σ 2·Re(X_k·e^{iωt})` over the harmonics, so the sine
/// amplitude is `−2·Im X` and the cosine's `2·Re X`. (The mean is dropped.)
pub(super) fn sync_coefficient(ratio: f64, harmonic: u16) -> (f64, f64) {
    let omega = 2.0 * PI * f64::from(harmonic);
    let slope = 2.0 * ratio;
    let antiderivative = |t: f64, offset: f64| -> (f64, f64) {
        let (inner_real, inner_imaginary) = (slope / (omega * omega), (slope * t + offset) / omega);
        let (c, s) = (cos(omega * t), sin(omega * t));
        (c * inner_real + s * inner_imaginary, c * inner_imaginary - s * inner_real)
    };
    let (mut real, mut imaginary) = (0.0, 0.0);
    let mut piece = 0.0_f64;
    loop {
        let (low, high) = (piece / ratio, ((piece + 1.0) / ratio).min(1.0));
        if low >= 1.0 {
            break;
        }
        let offset = -2.0 * piece - 1.0;
        let (high_real, high_imaginary) = antiderivative(high, offset);
        let (low_real, low_imaginary) = antiderivative(low, offset);
        real += high_real - low_real;
        imaginary += high_imaginary - low_imaginary;
        piece += 1.0;
    }
    (-2.0 * imaginary, 2.0 * real)
}

/// The amplitude of harmonic `harmonic` in formant frame `frame`: the sum of its three humps.
fn formant_amplitude(frame: usize, harmonic: u16) -> f64 {
    let h = f64::from(harmonic);
    HUMPS.get(frame).map_or(0.0, |humps| {
        humps
            .iter()
            .map(|(center, width, gain)| gain * exp(-(h - center) * (h - center) / (2.0 * width * width)))
            .sum()
    })
}

/// The amplitude of harmonic `harmonic` in tilt frame `frame`: it goes as a power of the harmonic
/// number, `h^(slope/6.02)`, so an octave up is `slope` decibels louder.
fn tilt_amplitude(frame: usize, harmonic: u16) -> f64 {
    let slope = TILT_START_DB + TILT_RANGE_DB * index_to_f64(frame) / index_to_f64(TILT_FRAMES - 1);
    pow(f64::from(harmonic), slope / DB_PER_OCTAVE_OF_ONE_OVER_H)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sine and cosine amplitudes of harmonic `harmonic` of `2·frac(r·t) − 1`, by quadrature of
    /// the cycle itself: sixteen-point Gauss–Legendre on each straight piece (exact for a polynomial
    /// times a slow exponential), with no use of the antiderivative above.
    fn by_quadrature(ratio: f64, harmonic: u16) -> (f64, f64) {
        const NODES: [f64; 8] = [
            0.095_012_509_837_637_44,
            0.281_603_550_779_258_9,
            0.458_016_777_657_227_4,
            0.617_876_244_402_643_8,
            0.755_404_408_355_003,
            0.865_631_202_387_831_8,
            0.944_575_023_073_232_6,
            0.989_400_934_991_649_9,
        ];
        const WEIGHTS: [f64; 8] = [
            0.189_450_610_455_068_5,
            0.182_603_415_044_923_6,
            0.169_156_519_395_002_5,
            0.149_595_988_816_576_7,
            0.124_628_971_255_533_9,
            0.095_158_511_682_492_78,
            0.062_253_523_938_647_89,
            0.027_152_459_411_754_09,
        ];
        let omega = 2.0 * PI * f64::from(harmonic);
        let (mut sine_part, mut cosine_part) = (0.0, 0.0);
        let pieces = (0_u32..).take_while(|piece| f64::from(*piece) / ratio < 1.0);
        for piece_index in pieces {
            let piece = f64::from(piece_index);
            let (piece_low, piece_high) = (piece / ratio, ((piece + 1.0) / ratio).min(1.0));
            // Each piece in sub-intervals short enough for sixteen nodes, at one per half cycle.
            let parts = u32::from(harmonic).saturating_mul(2).saturating_add(1);
            for part in 0..parts {
                let width = (piece_high - piece_low) / f64::from(parts);
                let low = piece_low + width * f64::from(part);
                let (sine_add, cosine_add) = gauss(&NODES, &WEIGHTS, (ratio, piece, omega), (low, width));
                sine_part += sine_add;
                cosine_part += cosine_add;
            }
        }
        (sine_part, cosine_part)
    }

    /// Gauss–Legendre over `[low, low + width]` of `2·(ratio·t − piece) − 1` times the sine and
    /// the cosine of `omega·t`, doubled: the sums over the nodes.
    fn gauss(
        nodes: &[f64; 8],
        weights: &[f64; 8],
        (ratio, piece, omega): (f64, f64, f64),
        (low, width): (f64, f64),
    ) -> (f64, f64) {
        let (middle, half) = (low + 0.5 * width, 0.5 * width);
        let mut sums = (0.0, 0.0);
        for (node, weight) in nodes.iter().zip(weights) {
            for sign in [-1.0, 1.0] {
                let t = middle + sign * node * half;
                let value = 2.0 * (ratio * t - piece) - 1.0;
                sums.0 += 2.0 * weight * half * value * sin(omega * t);
                sums.1 += 2.0 * weight * half * value * cos(omega * t);
            }
        }
        sums
    }

    #[test]
    fn the_sync_series_equals_the_quadrature_of_the_synced_cycle_within_a_millionth() {
        for ratio in [1.0, 1.5, 2.0, 3.5, 5.25, 8.0] {
            for harmonic in [1_u16, 2, 3, 7, 12, 31, 100] {
                let (sine_a, cosine_a) = sync_coefficient(ratio, harmonic);
                let (sine_b, cosine_b) = by_quadrature(ratio, harmonic);
                assert!(
                    (sine_a - sine_b).abs() < 1e-6 && (cosine_a - cosine_b).abs() < 1e-6,
                    "ratio {ratio}, harmonic {harmonic}: ({sine_a}, {cosine_a}) against ({sine_b}, {cosine_b})"
                );
            }
        }
    }

    #[test]
    fn a_ratio_of_one_is_a_rising_saw_a_sine_series_of_minus_two_over_pi_h() {
        for harmonic in 1_u16..20 {
            let (sine_part, cosine_part) = sync_coefficient(1.0, harmonic);
            assert!(
                (sine_part + 2.0 / (PI * f64::from(harmonic))).abs() < 1e-9,
                "{harmonic}: {sine_part}"
            );
            assert!(cosine_part.abs() < 1e-9, "{harmonic}: {cosine_part}");
        }
    }

    #[test]
    fn every_family_has_its_frames_and_a_value_round_trip() {
        assert_eq!(WaveFamily::Classic.frames(), 4);
        assert!((sync_ratio(WaveFamily::Sync.frames() - 1) - 8.0).abs() < 1e-12);
        for family in WaveFamily::ALL {
            assert_eq!(WaveFamily::from_value(family.value()), family);
        }
        assert_eq!(WaveFamily::EXTRA.map(WaveFamily::extra_index), [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn the_tilt_runs_from_twelve_decibels_down_to_two_down_an_octave() {
        let octave = |frame: usize| 20.0 * libm::log10(tilt_amplitude(frame, 8) / tilt_amplitude(frame, 4));
        assert!((octave(0) + 12.0).abs() < 1e-9, "{}", octave(0));
        assert!((octave(TILT_FRAMES - 1) + 2.0).abs() < 1e-9, "{}", octave(TILT_FRAMES - 1));
    }

    #[test]
    fn a_formant_frame_has_its_strongest_harmonic_at_its_first_hump() {
        for (frame, humps) in HUMPS.iter().enumerate().take(FORMANT_FRAMES) {
            let strongest = (1_u16..=64)
                .max_by(|a, b| formant_amplitude(frame, *a).total_cmp(&formant_amplitude(frame, *b)))
                .unwrap();
            let (center, _, _) = humps[0];
            assert!((f64::from(strongest) - center).abs() <= 1.0, "frame {frame}: {strongest}");
        }
    }
}
