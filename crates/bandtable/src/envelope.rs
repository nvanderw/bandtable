//! A per-sample ADSR envelope, with a linear or an exponential decay and release.
//!
//! Retriggering during the release, and releasing during the attack, both start from the
//! *current level*, never from zero or one, so the output has no click (the behavior of the TS
//! version this replaces).
//!
//! An exponential stage falls by the same number of decibels in every sample, as a struck string
//! does (plans/piano-voice.md, V.3), and ends at the −80 dB floor: a decay stops at the sustain
//! level, a release at silence. The attack is always linear.

use libm::powf;

/// −80 dB as a factor: where an exponential release ends and an exponential decay stops if the
/// sustain is lower.
const FLOOR: f32 = 1.0e-4;

/// How the decay and the release fall.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Curve {
    /// A straight line in amplitude.
    #[default]
    Linear,
    /// A straight line in decibels.
    Exponential,
}

impl Curve {
    /// The curve a patch-table value names: 0 is linear, 1 exponential. The table accepts only
    /// those two whole numbers; the value is read at its midpoint, so nothing else is possible.
    #[must_use]
    pub const fn from_value(value: f32) -> Self {
        if value < 0.5 { Self::Linear } else { Self::Exponential }
    }

    /// Its value in the patch table.
    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::Linear => 0.0,
            Self::Exponential => 1.0,
        }
    }
}

/// The shape of an envelope in seconds and level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrConfig {
    /// How the decay and the release fall.
    pub curve: Curve,
    /// Time to rise from the level at note-on to 1.
    pub attack_seconds: f32,
    /// Time to fall from 1 to the sustain level.
    pub decay_seconds: f32,
    /// The level held while the note is on, 0 to 1.
    pub sustain: f32,
    /// Time to fall from the level at note-off to 0.
    pub release_seconds: f32,
}

impl AdsrConfig {
    /// An envelope that is on at once, holds at 1 and stops at once.
    pub const GATE: Self = Self {
        curve: Curve::Linear,
        attack_seconds: 0.0,
        decay_seconds: 0.0,
        sustain: 1.0,
        release_seconds: 0.0,
    };
}

/// Which part of the envelope is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// The envelope generator. Its state is two numbers and a stage; nothing allocates.
#[derive(Clone, Copy, Debug)]
pub struct Adsr {
    attack_samples: f32,
    decay_samples: f32,
    sustain: f32,
    release_samples: f32,
    curve: Curve,
    stage: Stage,
    level: f32,
    /// The change per sample of a linear stage.
    step: f32,
    /// `true` while the running decay or release falls exponentially.
    exponential: bool,
    /// The factor per sample of an exponential stage.
    ratio: f32,
}

/// The number of samples in `seconds`, at least one so that a slope is always defined.
fn samples(seconds: f32, sample_rate: f32) -> f32 {
    (seconds * sample_rate).max(1.0)
}

impl Adsr {
    /// An idle envelope for a sample rate.
    #[must_use]
    pub fn new(config: AdsrConfig, sample_rate: f32) -> Self {
        Self {
            attack_samples: samples(config.attack_seconds, sample_rate),
            decay_samples: samples(config.decay_seconds, sample_rate),
            sustain: config.sustain.clamp(0.0, 1.0),
            release_samples: samples(config.release_seconds, sample_rate),
            curve: config.curve,
            stage: Stage::Idle,
            level: 0.0,
            step: 0.0,
            exponential: false,
            ratio: 1.0,
        }
    }

    /// Starts the decay from the current level to the sustain.
    fn begin_decay(&mut self) {
        self.stage = Stage::Decay;
        if self.curve == Curve::Exponential {
            self.exponential = true;
            self.ratio = powf(self.sustain.max(FLOOR) / self.level, 1.0 / self.decay_samples);
        } else {
            self.exponential = false;
            self.step = (self.sustain - 1.0) / self.decay_samples;
        }
    }

    /// Takes new times and a new sustain level, from the next stage on (plans/archive/player.md, P.7).
    ///
    /// A running attack or release keeps its slope; the next stage uses the new times. A held
    /// note does not jump to a new sustain level: it glides there over the decay time, as a decay
    /// would, so a sustain slider moved while a note holds is heard without a click.
    pub fn configure(&mut self, config: AdsrConfig, sample_rate: f32) {
        self.attack_samples = samples(config.attack_seconds, sample_rate);
        self.decay_samples = samples(config.decay_seconds, sample_rate);
        self.release_samples = samples(config.release_seconds, sample_rate);
        self.curve = config.curve;
        let sustain = config.sustain.clamp(0.0, 1.0);
        let changed = (sustain - self.sustain).abs() > f32::EPSILON;
        self.sustain = sustain;
        if changed && matches!(self.stage, Stage::Decay | Stage::Sustain) {
            // The glide to a new sustain level is linear whichever way the level moves.
            self.stage = Stage::Decay;
            self.exponential = false;
            self.step = (self.sustain - self.level) / self.decay_samples;
        }
    }

    /// Starts (or restarts) the attack from the current level.
    pub fn note_on(&mut self) {
        self.stage = Stage::Attack;
        self.exponential = false;
        self.step = (1.0 - self.level) / self.attack_samples;
    }

    /// Starts the release from the current level. Does nothing if the envelope is idle.
    pub fn note_off(&mut self) {
        self.release_over(self.release_samples);
    }

    /// Releases from the current level over `samples_to_zero` samples (a fast fade for stealing).
    pub fn release_over(&mut self, samples_to_zero: f32) {
        if self.stage == Stage::Idle {
            return;
        }
        self.stage = Stage::Release;
        let samples_to_zero = samples_to_zero.max(1.0);
        if self.curve == Curve::Exponential {
            self.exponential = true;
            // A level at the floor, or so near it that the ratio rounds to 1 in `f32` (1.00000034e-4
            // over 22 samples), would never fall: it falls to silence in one sample instead.
            let ratio = powf(FLOOR / self.level, 1.0 / samples_to_zero);
            self.ratio = if ratio < 1.0 { ratio } else { 0.0 };
        } else {
            self.exponential = false;
            self.step = -self.level / samples_to_zero;
        }
    }

    /// Stops at once and silently.
    pub const fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.level = 0.0;
        self.step = 0.0;
    }

    /// `true` once the envelope has finished its release (or was never started).
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    /// `true` while the release is running.
    #[must_use]
    pub fn is_releasing(&self) -> bool {
        self.stage == Stage::Release
    }

    /// The current level.
    #[must_use]
    pub const fn level(&self) -> f32 {
        self.level
    }

    /// Advances one sample and returns the new level.
    pub fn next_sample(&mut self) -> f32 {
        match self.stage {
            Stage::Idle | Stage::Sustain => {}
            Stage::Attack => {
                self.level += self.step;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.begin_decay();
                }
            }
            Stage::Decay => {
                if self.decay_arrived() {
                    self.level = self.sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Release => {
                if self.release_ended() {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.level
    }

    /// Takes one decay step; `true` once the level has reached the sustain.
    fn decay_arrived(&mut self) -> bool {
        if self.exponential {
            self.level *= self.ratio;
            return self.level <= self.sustain.max(FLOOR);
        }
        self.level += self.step;
        // A decay usually falls to the sustain level; after a raised sustain it rises.
        if self.step > 0.0 {
            self.level >= self.sustain
        } else {
            self.level <= self.sustain
        }
    }

    /// Takes one release step; `true` once the level has reached silence.
    fn release_ended(&mut self) -> bool {
        if self.exponential {
            self.level *= self.ratio;
            return self.level <= FLOOR;
        }
        self.level += self.step;
        self.level <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 samples per second makes 0.1 s ten samples.
    const RATE: f32 = 100.0;

    fn config() -> AdsrConfig {
        AdsrConfig {
            curve: Curve::Linear,
            attack_seconds: 0.1,
            decay_seconds: 0.2,
            sustain: 0.5,
            release_seconds: 0.4,
        }
    }

    fn run(envelope: &mut Adsr, count: usize) -> alloc::vec::Vec<f32> {
        (0..count).map(|_| envelope.next_sample()).collect()
    }

    #[test]
    fn an_idle_envelope_stays_at_zero() {
        let mut envelope = Adsr::new(config(), RATE);
        assert!(envelope.is_idle());
        assert!(run(&mut envelope, 20).iter().all(|level| *level == 0.0));
        envelope.note_off();
        assert!(envelope.is_idle());
    }

    #[test]
    fn the_attack_rises_linearly_to_one_in_the_attack_time() {
        let mut envelope = Adsr::new(config(), RATE);
        envelope.note_on();
        let levels = run(&mut envelope, 10);
        for (index, level) in levels.iter().enumerate() {
            let expected = f32::from(u8::try_from(index).unwrap() + 1) / 10.0;
            assert!((level - expected).abs() < 1e-5, "{index}: {level}");
        }
        assert!((levels[9] - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_decay_falls_linearly_to_the_sustain_and_holds() {
        let mut envelope = Adsr::new(config(), RATE);
        envelope.note_on();
        run(&mut envelope, 10);
        let decay = run(&mut envelope, 20);
        assert!((decay[9] - 0.75).abs() < 1e-4);
        assert!((decay[19] - 0.5).abs() < 1e-5);
        let held = run(&mut envelope, 50);
        assert!(held.iter().all(|level| (level - 0.5).abs() < 1e-5));
    }

    #[test]
    fn the_release_falls_from_the_current_level_to_zero_then_idles() {
        let mut envelope = Adsr::new(config(), RATE);
        envelope.note_on();
        run(&mut envelope, 30);
        envelope.note_off();
        assert!(envelope.is_releasing());
        let release = run(&mut envelope, 40);
        assert!((release[19] - 0.25).abs() < 1e-4);
        assert_eq!(release[39], 0.0);
        assert!(envelope.is_idle());
        assert!(run(&mut envelope, 5).iter().all(|level| *level == 0.0));
    }

    #[test]
    fn releasing_during_the_attack_starts_from_the_level_reached() {
        let mut envelope = Adsr::new(config(), RATE);
        envelope.note_on();
        run(&mut envelope, 5);
        let at_release = envelope.level();
        assert!((at_release - 0.5).abs() < 1e-5);
        envelope.note_off();
        let first = envelope.next_sample();
        assert!(first < at_release && first > 0.45, "{first}");
    }

    #[test]
    fn retriggering_during_the_release_starts_from_the_current_level() {
        let mut envelope = Adsr::new(config(), RATE);
        envelope.note_on();
        run(&mut envelope, 30);
        envelope.note_off();
        run(&mut envelope, 20);
        let level_at_retrigger = envelope.level();
        assert!((level_at_retrigger - 0.25).abs() < 1e-4);
        envelope.note_on();
        let after = run(&mut envelope, 8);
        assert!(after[0] > level_at_retrigger, "rises at once, from where it was");
        assert!(after.windows(2).all(|pair| pair[1] >= pair[0]));
        let reaches_one = run(&mut envelope, 10);
        assert_eq!(reaches_one.iter().copied().fold(0.0_f32, f32::max), 1.0);
    }

    #[test]
    fn a_zero_attack_and_release_are_a_gate() {
        let mut envelope = Adsr::new(AdsrConfig::GATE, RATE);
        envelope.note_on();
        assert_eq!(envelope.next_sample(), 1.0);
        envelope.note_off();
        assert_eq!(envelope.next_sample(), 0.0);
        assert!(envelope.is_idle());
    }

    #[test]
    fn levels_stay_within_zero_and_one_under_any_sequence_of_events() {
        bandtable_proptest::check!(
            "envelope_level_in_range_with_configure",
            |source| { source.vec_of(0, 60, |s| { (s.usize_in(0, 4), s.usize_in(1, 30), s.usize_in(0, 100)) }) },
            |steps| {
                let mut envelope = Adsr::new(config(), RATE);
                steps.iter().all(|(action, count, percent)| {
                    match action {
                        0 => envelope.note_on(),
                        1 => envelope.note_off(),
                        2 => envelope.release_over(3.0),
                        3 => envelope.configure(sustain_at(*percent), RATE),
                        _ => envelope.reset(),
                    }
                    (0..*count).all(|_| (0.0..=1.0).contains(&envelope.next_sample()))
                })
            }
        );
    }

    /// The test envelope with its sustain at `percent` and its times scaled with it too.
    fn sustain_at(percent: usize) -> AdsrConfig {
        let fraction = f32::from(u8::try_from(percent).unwrap_or(0)) / 100.0;
        AdsrConfig {
            curve: Curve::Linear,
            attack_seconds: 0.01 + fraction * 0.2,
            decay_seconds: 0.05 + fraction * 0.3,
            sustain: fraction,
            release_seconds: 0.02 + fraction * 0.5,
        }
    }

    #[test]
    fn a_new_sustain_level_is_reached_by_a_glide_not_a_jump() {
        let mut envelope = Adsr::new(config(), RATE);
        envelope.note_on();
        run(&mut envelope, 40); // attack 10 samples, decay 20: now holding at 0.5
        assert!((envelope.level() - 0.5).abs() < 1e-6);
        envelope.configure(sustain_at(90), RATE);
        let rising = run(&mut envelope, 60);
        assert!(rising.windows(2).all(|pair| pair[1] >= pair[0] - 1e-7));
        assert!((rising[0] - 0.5).abs() < 0.05, "no jump: {}", rising[0]);
        assert!((rising.last().unwrap() - 0.9).abs() < 1e-5);
        envelope.configure(sustain_at(10), RATE);
        let falling = run(&mut envelope, 60);
        assert!(falling.windows(2).all(|pair| pair[1] <= pair[0] + 1e-7));
        assert!((falling.last().unwrap() - 0.1).abs() < 1e-5);
    }

    fn exponential() -> AdsrConfig {
        AdsrConfig {
            curve: Curve::Exponential,
            ..config()
        }
    }

    /// The decibels between consecutive samples of a falling run.
    fn db_steps(levels: &[f32]) -> alloc::vec::Vec<f32> {
        levels.windows(2).map(|pair| 20.0 * libm::log10f(pair[1] / pair[0])).collect()
    }

    #[test]
    fn an_exponential_decay_falls_equal_decibels_in_equal_times_to_the_sustain() {
        let mut envelope = Adsr::new(exponential(), RATE);
        envelope.note_on();
        run(&mut envelope, 10);
        let decay = run(&mut envelope, 20);
        assert!(decay.windows(2).all(|pair| pair[1] < pair[0]), "monotone");
        let steps = db_steps(&decay[..19]);
        assert!(steps.iter().all(|step| (step - steps[0]).abs() < 1e-3), "{steps:?}");
        assert!((decay[19] - 0.5).abs() < 1e-6, "arrives at the sustain");
        assert!(run(&mut envelope, 30).iter().all(|level| (level - 0.5).abs() < 1e-6));
    }

    #[test]
    fn an_exponential_release_falls_80_db_in_the_release_time_and_ends() {
        let mut envelope = Adsr::new(exponential(), RATE);
        envelope.note_on();
        run(&mut envelope, 30);
        let at_release = envelope.level();
        envelope.note_off();
        let release = run(&mut envelope, 41);
        assert!(release.windows(2).all(|pair| pair[1] <= pair[0]), "monotone");
        let steps = db_steps(&release[..38]);
        assert!(steps.iter().all(|step| (step - steps[0]).abs() < 1e-2), "{steps:?}");
        let total_db = 20.0 * libm::log10f(1.0e-4 / at_release);
        assert!((steps[0] * 40.0 - total_db).abs() < 0.5, "the fall spans the release time");
        // Rounding may leave the last sample of the 40 a hair above the floor; the next ends it.
        assert_eq!(release[40], 0.0);
        assert!(envelope.is_idle());
    }

    #[test]
    fn an_exponential_release_a_hair_above_the_floor_ends_at_once() {
        let mut envelope = Adsr::new(exponential(), RATE);
        envelope.note_on();
        envelope.stage = Stage::Release;
        envelope.level = 1.000_000_34e-4;
        assert_eq!(
            powf(FLOOR / envelope.level, 1.0 / 22.0),
            1.0,
            "the case: the ratio rounds to 1"
        );
        envelope.release_over(22.0);
        assert_eq!(envelope.next_sample(), 0.0);
        assert!(envelope.is_idle());
    }

    #[test]
    fn an_exponential_envelope_retriggers_from_its_level_and_always_reaches_idle() {
        bandtable_proptest::check!(
            "envelope_exponential_levels_and_idle",
            |source| source.vec_of(0, 60, |s| (s.usize_in(0, 4), s.usize_in(1, 30), s.usize_in(0, 100))),
            |steps| {
                let mut envelope = Adsr::new(exponential(), RATE);
                let kept_in_range = steps.iter().all(|(action, count, percent)| {
                    let before = envelope.level();
                    match action {
                        0 => envelope.note_on(),
                        1 => envelope.note_off(),
                        2 => envelope.release_over(3.0),
                        3 => envelope.configure(
                            AdsrConfig {
                                curve: Curve::Exponential,
                                ..sustain_at(*percent)
                            },
                            RATE,
                        ),
                        _ => envelope.reset(),
                    }
                    // No event moves the level; only the samples do.
                    let unmoved = *action == 4 || (envelope.level() - before).abs() < f32::EPSILON;
                    unmoved && (0..*count).all(|_| (0.0..=1.0).contains(&envelope.next_sample()))
                });
                envelope.note_off();
                let fell = (0..2000).any(|_| {
                    envelope.next_sample();
                    envelope.is_idle()
                });
                kept_in_range && fell
            }
        );
    }

    #[test]
    fn an_exponential_attack_is_still_linear() {
        let mut envelope = Adsr::new(exponential(), RATE);
        envelope.note_on();
        let levels = run(&mut envelope, 10);
        for (index, level) in levels.iter().enumerate() {
            let expected = f32::from(u8::try_from(index).unwrap() + 1) / 10.0;
            assert!((level - expected).abs() < 1e-5, "{index}: {level}");
        }
    }

    #[test]
    fn new_times_apply_from_the_next_stage() {
        let mut envelope = Adsr::new(config(), RATE);
        envelope.note_on();
        run(&mut envelope, 5); // halfway up a 10-sample attack
        // A slower attack set now does not slow the attack already running.
        envelope.configure(
            AdsrConfig {
                attack_seconds: 10.0,
                ..config()
            },
            RATE,
        );
        let rest = run(&mut envelope, 5);
        assert!((rest.last().unwrap() - 1.0).abs() < 1e-6);
    }
}
