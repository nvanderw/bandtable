//! The few float ↔ integer conversions the synth needs, in one place.
//!
//! Rust's `as` from a float to an integer saturates and maps NaN to 0, so these never misbehave.
//! They exist because the workspace denies `as` casts everywhere else.

/// The index of the table entry at or below `position` (a non-negative position; negatives and
/// NaN give 0).
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a saturating float-to-integer truncation, the only way to floor"
)]
pub(crate) const fn floor_index(position: f64) -> usize {
    position as usize
}

/// An `f64` rounded to the nearest `f32`.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "rounds to the nearest f32, the only way to narrow"
)]
pub(crate) const fn narrow(value: f64) -> f32 {
    value as f32
}

/// A small non-negative whole number as an `f64`. Values above `u32::MAX` saturate.
pub(crate) fn index_to_f64(index: usize) -> f64 {
    f64::from(u32::try_from(index).unwrap_or(u32::MAX))
}

/// A frame count as an `f64`: exact below 2⁵³, which is about 6,000 years at 48 kHz.
#[expect(
    clippy::as_conversions,
    clippy::cast_precision_loss,
    reason = "frame counts stay far below 2^53, where the conversion is exact"
)]
pub(crate) const fn frames_to_f64(frames: u64) -> f64 {
    frames as f64
}

/// Whole frames in `seconds` of audio at `sample_rate`, rounded down; negative or NaN give 0.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a saturating float-to-integer truncation"
)]
pub(crate) fn seconds_to_frames(seconds: f64, sample_rate: f64) -> u64 {
    (seconds * sample_rate) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_saturate_and_never_panic() {
        assert_eq!(floor_index(3.99), 3);
        assert_eq!(floor_index(-1.0), 0);
        assert_eq!(floor_index(f64::NAN), 0);
        assert_eq!(floor_index(f64::INFINITY), usize::MAX);
        assert_eq!(seconds_to_frames(1.5, 48_000.0), 72_000);
        assert_eq!(seconds_to_frames(-1.0, 48_000.0), 0);
        assert_eq!(index_to_f64(4096).to_bits(), 4096.0_f64.to_bits());
        assert_eq!(frames_to_f64(48_000).to_bits(), 48_000.0_f64.to_bits());
        assert_eq!(narrow(0.5).to_bits(), 0.5_f32.to_bits());
    }
}
