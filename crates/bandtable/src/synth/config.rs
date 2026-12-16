//! Synth configuration validation and host note-event constructors.

use core::fmt;

use libm::pow;

use crate::cast::narrow;
use crate::event_queue::{EventKind, NoteKey, SynthEvent};
use crate::patch::{Patch, PatchId};
use crate::voice_config::VoiceConfig;
use crate::wavetable::{Kernel, WAVETABLE_MAKE_UP_DB};

/// Lowest supported audio sample rate in hertz. Keeps reverb delay lines and damping filters well
/// away from underflow (`low + high > 0`).
pub const MIN_SAMPLE_RATE: f32 = 1_000.0;

/// Highest supported audio sample rate in hertz. Covers standard and high-rate PCM while bounding
/// startup delay-line allocations.
pub const MAX_SAMPLE_RATE: f32 = 768_000.0;

/// The master gain an unleveled saw at middle C would be mixed at; the default is this raised by the
/// make-up for the tables' loudness gains (plans/archive/synth-polish.md, P.3), so a saw at middle C plays at
/// it, and a sine, whose gain is 1, that much louder.
const BASE_MASTER_GAIN: f64 = 0.15;

/// How a synth is built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SynthConfig {
    /// How many notes can sound at once (must be at least 1).
    pub voices: usize,
    /// How many events can wait in the queue (must be at least 1).
    pub queue_capacity: usize,
    /// The gain applied to the sum of the voices, before the limiter (finite and non-negative).
    /// Low enough that most textures never reach the limiter: it is a safety net for the densest
    /// ones.
    pub master_gain: f32,
    /// The sound of every voice.
    pub voice: VoiceConfig,
    /// The summation kernel of the wavetables the synth starts with, built in [`super::Synth::new`].
    pub kernel: Kernel,
    /// The seed of every note's noise, mixed with the note's key: a score renders the same noise
    /// whatever voice a note lands in.
    pub seed: u32,
}

impl Default for SynthConfig {
    fn default() -> Self {
        Self {
            voices: 24,
            queue_capacity: 8192,
            master_gain: narrow(BASE_MASTER_GAIN * pow(10.0, WAVETABLE_MAKE_UP_DB / 20.0)),
            voice: VoiceConfig::default(),
            kernel: Kernel::default(),
            seed: 0x5EED_0001,
        }
    }
}

/// A synth configuration or sample rate that violates construction invariants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidSynthConfig {
    /// `voices` must be at least 1.
    ZeroVoices,
    /// `queue_capacity` must be at least 1.
    ZeroQueueCapacity,
    /// `master_gain` must be finite and non-negative.
    InvalidMasterGain,
    /// `sample_rate` must be finite and within `[MIN_SAMPLE_RATE, MAX_SAMPLE_RATE]`.
    InvalidSampleRate,
    /// `voice` contains a setting that is out of range or not finite.
    InvalidVoice,
}

impl fmt::Display for InvalidSynthConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroVoices => formatter.write_str("synth voice count must be at least 1"),
            Self::ZeroQueueCapacity => formatter.write_str("synth event queue capacity must be at least 1"),
            Self::InvalidMasterGain => formatter.write_str("synth master gain must be finite and non-negative"),
            Self::InvalidSampleRate => {
                write!(
                    formatter,
                    "synth sample rate must be finite and within [{MIN_SAMPLE_RATE}, {MAX_SAMPLE_RATE}] Hz"
                )
            }
            Self::InvalidVoice => formatter.write_str("synth initial voice config is out of range or not finite"),
        }
    }
}

impl core::error::Error for InvalidSynthConfig {}

impl SynthConfig {
    /// Checks all construction invariants for `self` and `sample_rate`.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidSynthConfig`] if any capacity, gain, voice parameter, or sample rate is
    /// invalid.
    pub fn validate(&self, sample_rate: f32) -> Result<(), InvalidSynthConfig> {
        if self.voices == 0 {
            return Err(InvalidSynthConfig::ZeroVoices);
        }
        if self.queue_capacity == 0 {
            return Err(InvalidSynthConfig::ZeroQueueCapacity);
        }
        if !self.master_gain.is_finite() || self.master_gain < 0.0 {
            return Err(InvalidSynthConfig::InvalidMasterGain);
        }
        if !sample_rate.is_finite() || !(MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&sample_rate) {
            return Err(InvalidSynthConfig::InvalidSampleRate);
        }
        let initial = Patch {
            voice: self.voice,
            ..Patch::default()
        };
        initial.validate().map_err(|_| InvalidSynthConfig::InvalidVoice)
    }
}

/// What a note is, for [`note_events`]: its identity, pitch, loudness and patch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteSpec {
    /// The note's identity.
    pub key: NoteKey,
    /// Its pitch in hertz.
    pub frequency_hz: f32,
    /// Its loudness, 0 to 1.
    pub velocity: f32,
    /// The patch it plays with.
    pub patch: PatchId,
}

/// A convenience for hosts: a note-on and its note-off, as two events at frames.
#[must_use]
pub fn note_events(note: NoteSpec, start: u64, end: u64) -> [SynthEvent; 2] {
    [
        SynthEvent {
            frame: start,
            kind: EventKind::NoteOn {
                key: note.key,
                frequency_hz: note.frequency_hz,
                velocity: note.velocity,
                patch: note.patch,
            },
        },
        SynthEvent {
            frame: end.max(start),
            kind: EventKind::NoteOff { key: note.key },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::Synth;

    #[test]
    fn default_config_validates_and_invalid_inputs_are_rejected() {
        let base = SynthConfig::default();
        assert_eq!(base.validate(48_000.0), Ok(()));
        assert_eq!(base.validate(MIN_SAMPLE_RATE), Ok(()));
        assert_eq!(base.validate(MAX_SAMPLE_RATE), Ok(()));
        assert_eq!(
            SynthConfig { voices: 0, ..base }.validate(48_000.0),
            Err(InvalidSynthConfig::ZeroVoices)
        );
        assert_eq!(
            SynthConfig {
                queue_capacity: 0,
                ..base
            }
            .validate(48_000.0),
            Err(InvalidSynthConfig::ZeroQueueCapacity)
        );
        for bad_gain in [-0.01, f32::NAN, f32::INFINITY] {
            assert_eq!(
                SynthConfig {
                    master_gain: bad_gain,
                    ..base
                }
                .validate(48_000.0),
                Err(InvalidSynthConfig::InvalidMasterGain)
            );
        }
        for bad_rate in [
            0.0,
            -48_000.0,
            6.0,
            MIN_SAMPLE_RATE - 1.0,
            MAX_SAMPLE_RATE + 1.0,
            1e12,
            f32::MAX,
            f32::NAN,
            f32::INFINITY,
        ] {
            assert_eq!(base.validate(bad_rate), Err(InvalidSynthConfig::InvalidSampleRate));
        }
        let mut bad_voice = base;
        bad_voice.voice.morph = 99.0;
        assert_eq!(bad_voice.validate(48_000.0), Err(InvalidSynthConfig::InvalidVoice));
        let mut bad_steal = base;
        bad_steal.voice.steal_fade_seconds = f32::INFINITY;
        assert_eq!(bad_steal.validate(48_000.0), Err(InvalidSynthConfig::InvalidVoice));
    }

    #[test]
    fn synth_new_agrees_with_config_validate_across_generated_inputs() {
        const GAINS: [f32; 4] = [-0.1, f32::NAN, f32::INFINITY, 0.25];
        const RATES: [f32; 9] = [
            0.0,
            -8_000.0,
            6.0,
            1e12,
            f32::NAN,
            f32::INFINITY,
            MIN_SAMPLE_RATE,
            8_000.0,
            48_000.0,
        ];
        const STEAL_FADES: [f32; 4] = [-0.01, f32::INFINITY, f32::NAN, 0.002];

        bandtable_proptest::check_all!(
            "synth_new_matches_validate",
            |source| {
                let voices = source.usize_in(0, 4);
                let queue_capacity = source.usize_in(0, 8);
                let gain = *source.choose(&GAINS).unwrap_or(&0.25);
                let rate = *source.choose(&RATES).unwrap_or(&8_000.0);
                let steal = *source.choose(&STEAL_FADES).unwrap_or(&0.002);
                (voices, queue_capacity, gain, rate, steal)
            },
            |(voices, queue_capacity, master_gain, sample_rate, steal_fade_seconds)| {
                let config = SynthConfig {
                    voices: *voices,
                    queue_capacity: *queue_capacity,
                    master_gain: *master_gain,
                    voice: VoiceConfig {
                        steal_fade_seconds: *steal_fade_seconds,
                        ..VoiceConfig::default()
                    },
                    kernel: Kernel::Dirichlet,
                    ..SynthConfig::default()
                };
                match (config.validate(*sample_rate), Synth::new(config, *sample_rate)) {
                    (Ok(()), Ok(synth)) => (synth.sample_rate() - *sample_rate).abs() <= f32::EPSILON,
                    (Err(expected), Err(actual)) => expected == actual,
                    _ => false,
                }
            }
        );
    }

    #[test]
    fn note_events_always_order_note_off_at_or_after_note_on() {
        bandtable_proptest::check!(
            "note_events_frame_order",
            |source| {
                let key = u32::try_from(source.usize_in(0, 1024)).unwrap_or(0);
                let patch = u32::try_from(source.usize_in(0, 15)).unwrap_or(0);
                let start = source.any_u64();
                let end = source.any_u64();
                (key, patch, start, end)
            },
            |(key, patch, start, end)| {
                let spec = NoteSpec {
                    key: NoteKey(*key),
                    frequency_hz: 440.0,
                    velocity: 0.75,
                    patch: PatchId::new(*patch).unwrap_or(PatchId::FIRST),
                };
                let [on, off] = note_events(spec, *start, *end);
                on.frame == *start
                    && off.frame >= on.frame
                    && off.frame == (*end).max(*start)
                    && matches!(
                        on.kind,
                        EventKind::NoteOn { key: k, patch: p, .. } if k == spec.key && p == spec.patch
                    )
                    && matches!(off.kind, EventKind::NoteOff { key: k } if k == spec.key)
            }
        );
    }
}
