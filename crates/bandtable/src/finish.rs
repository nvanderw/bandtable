//! The last steps of a voice's sample: the noise mixed in before the filter, and the level and
//! balance applied after it.

use crate::movers::NOISE_GAIN;
use crate::unison::copy_gains;

/// The oscillator's two channels with `noise` (0 to 1) of white noise mixed in: a crossfade, so
/// 1 is noise alone. `sample` is one white noise sample, −1 to 1, used for both channels.
pub(crate) fn mix_noise([left, right]: [f32; 2], noise: f32, sample: f32) -> [f32; 2] {
    let hiss = sample * NOISE_GAIN * noise;
    [left * (1.0 - noise) + hiss, right * (1.0 - noise) + hiss]
}

/// The oscillator's two channels with `level` (0 to 1) of the FM pair's `sample` (−1 to 1) in
/// them: a crossfade, so 1 is the FM pair alone, centred.
pub(crate) fn mix_fm([left, right]: [f32; 2], level: f32, sample: f32) -> [f32; 2] {
    let fm = sample * level;
    [left * (1.0 - level) + fm, right * (1.0 - level) + fm]
}

/// The two channels at the loudness envelope's level times `gain`, balanced toward `pan` (−1 left
/// to 1 right) when it is not zero: a voice's own balance, on top of its patch's pan.
pub(crate) fn level_and_balance(channels: [f32; 2], level: f32, gain: f32, pan: f32) -> [f32; 2] {
    let [leveled_left, leveled_right] = channels.map(|channel| channel * level * gain);
    if pan.abs() <= f32::EPSILON {
        return [leveled_left, leveled_right];
    }
    let [balance_left, balance_right] = copy_gains(1, pan.clamp(-1.0, 1.0), 1.0);
    [leveled_left * balance_left, leveled_right * balance_right]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_noise_of_one_is_the_noise_alone_and_zero_is_the_oscillator() {
        assert_eq!(mix_noise([0.3, -0.6], 0.0, 0.9), [0.3, -0.6]);
        let alone = mix_noise([0.3, -0.6], 1.0, 0.8);
        assert!((alone[0] - 0.8 * NOISE_GAIN).abs() < 1e-6 && alone[0].to_bits() == alone[1].to_bits());
    }

    #[test]
    fn a_balance_of_zero_leaves_the_channels_and_the_ends_silence_one_side() {
        assert_eq!(level_and_balance([0.5, 0.25], 1.0, 1.0, 0.0), [0.5, 0.25]);
        let [right_only_left, right_only_right] = level_and_balance([1.0, 1.0], 1.0, 1.0, 1.0);
        assert!(right_only_left.abs() < 1e-6 && right_only_right > 1.0);
        let [left_only_left, left_only_right] = level_and_balance([1.0, 1.0], 0.5, 0.5, -1.0);
        assert!(left_only_right.abs() < 1e-6 && left_only_left > 0.25);
    }
}
