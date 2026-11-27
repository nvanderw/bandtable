//! A per-sample linear ADSR envelope.
//!
//! Retriggering during the release, and releasing during the attack, both start from the
//! *current level*, never from zero or one, so the output has no click (the behaviour of the TS
//! version this replaces).

/// The shape of an envelope in seconds and level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrConfig {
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
    stage: Stage,
    level: f32,
    step: f32,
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
            stage: Stage::Idle,
            level: 0.0,
            step: 0.0,
        }
    }

    /// Takes new times and a new sustain level, from the next stage on (plans/player.md, P.7).
    ///
    /// A running attack or release keeps its slope; the next stage uses the new times. A held
    /// note does not jump to a new sustain level: it glides there over the decay time, as a decay
    /// would, so a sustain slider moved while a note holds is heard without a click.
    pub fn configure(&mut self, config: AdsrConfig, sample_rate: f32) {
        self.attack_samples = samples(config.attack_seconds, sample_rate);
        self.decay_samples = samples(config.decay_seconds, sample_rate);
        self.release_samples = samples(config.release_seconds, sample_rate);
        let sustain = config.sustain.clamp(0.0, 1.0);
        let changed = (sustain - self.sustain).abs() > f32::EPSILON;
        self.sustain = sustain;
        if changed && matches!(self.stage, Stage::Decay | Stage::Sustain) {
            self.stage = Stage::Decay;
            self.step = (self.sustain - self.level) / self.decay_samples;
        }
    }

    /// Starts (or restarts) the attack from the current level.
    pub fn note_on(&mut self) {
        self.stage = Stage::Attack;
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
        self.step = -self.level / samples_to_zero.max(1.0);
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
                    self.stage = Stage::Decay;
                    self.step = (self.sustain - 1.0) / self.decay_samples;
                }
            }
            Stage::Decay => {
                self.level += self.step;
                // A decay usually falls to the sustain level; after a raised sustain it rises.
                let arrived = if self.step > 0.0 {
                    self.level >= self.sustain
                } else {
                    self.level <= self.sustain
                };
                if arrived {
                    self.level = self.sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Release => {
                self.level += self.step;
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = Stage::Idle;
                }
            }
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 100 samples per second makes 0.1 s ten samples.
    const RATE: f32 = 100.0;

    fn config() -> AdsrConfig {
        AdsrConfig {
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
        assert!(
            after[0] > level_at_retrigger,
            "rises at once, from where it was"
        );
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
        mt_proptest::check!(
            "envelope_level_in_range_with_configure",
            |source| {
                source.vec_of(0, 60, |s| {
                    (s.usize_in(0, 4), s.usize_in(1, 30), s.usize_in(0, 100))
                })
            },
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
