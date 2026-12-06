//! What moves a voice's settings: its envelopes, its LFOs, the note's noise, and the modulation
//! slots that route all of them to targets (`modulation.rs`).

use libm::log2f;

use crate::drift::Drift;
use crate::envelope::{Adsr, AdsrConfig};
use crate::glide::Glide;
use crate::lfo::Lfo;
use crate::modulation::{EG_COUNT, LFO_COUNT, SOURCE_COUNT, Source, Target};
use crate::noise::Noise;
use crate::router::{Offsets, Router, Sources};
use crate::unison::MAX_COPIES;
use crate::voice_config::VoiceConfig;

/// How much of a uniform noise sample is mixed in at a noise amount of 1: its peak is 0.5.
pub(crate) const NOISE_GAIN: f32 = 0.5;

/// Whether envelopes keep the voice sounding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LevelFeed {
    /// No envelope feeds the level: the voice sounds until a note-off fades it out.
    Gate,
    /// Some envelope feeds the level, and the voice sounds while one of them runs.
    Envelopes {
        /// Whether one of them is still running.
        running: bool,
    },
}

/// The envelopes, LFOs, noise and routing of one voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Movers {
    envelopes: [Adsr; EG_COUNT],
    lfos: [Lfo; LFO_COUNT],
    noise: Noise,
    router: Router,
    /// How far a legato note has moved the pitch from the note's own.
    glide: Glide,
    /// The slow wander of each copy's pitch and of the cutoff.
    drift: Drift,
    /// The envelopes that feed the level, as of the last [`Movers::refresh_feeds`].
    level_feeds: [bool; EG_COUNT],
    sample_rate: f32,
    /// The key source: octaves from middle C divided by 4, from −1 to 1.
    key: f32,
    /// A value drawn once for the note.
    random: f32,
    /// Seconds since the note started, for the LFOs' fade-in.
    age_seconds: f32,
}

/// An envelope follows its on/off switch. One switched on while the note is held starts; one switched
/// off is released, not cut (its routes are fading out, and a step would click). One that already
/// releases keeps its slope: every edit of the patch comes through here, and a release started again
/// each time would never end while a knob is dragged.
fn follow_switch(envelope: &mut Adsr, on: bool, released: bool) {
    if on && envelope.is_idle() && !released {
        envelope.note_on();
    } else if !on && !envelope.is_releasing() {
        envelope.note_off();
    }
}

impl Movers {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            envelopes: [Adsr::new(AdsrConfig::GATE, sample_rate); EG_COUNT],
            lfos: [Lfo::new(); LFO_COUNT],
            noise: Noise::unseeded(),
            router: Router::new(),
            glide: Glide::default(),
            drift: Drift::new(sample_rate),
            level_feeds: [false; EG_COUNT],
            sample_rate,
            key: 0.0,
            random: 0.0,
            age_seconds: 0.0,
        }
    }

    /// Starts a note: the generator is seeded from the synth's seed and the note's key alone, the
    /// LFOs restart, the envelopes that are on start their attacks from where they are (no click
    /// if the voice still rings), and the slots take their settings.
    pub(crate) fn start(&mut self, (seed, key): (u32, u32), config: &VoiceConfig, key_octaves: f32) {
        self.noise = Noise::new(seed, key);
        self.drift.start((seed, key), config.drift);
        for lfo in &mut self.lfos {
            lfo.start(&mut self.noise);
        }
        self.random = self.noise.next();
        self.router.start(&config.slots);
        self.key = (key_octaves / 4.0).clamp(-1.0, 1.0);
        self.age_seconds = 0.0;
        self.glide.reset();
        self.reset();
        self.adopt(config, false);
    }

    /// Takes the envelopes' times and the LFOs' rates (their phase is continuous, so nothing
    /// jumps). An envelope switched on while a note is held starts; one switched off stops.
    pub(crate) fn adopt(&mut self, config: &VoiceConfig, released: bool) {
        for (envelope, setting) in self.envelopes.iter_mut().zip(&config.envelopes) {
            envelope.configure(setting.adsr, self.sample_rate);
            follow_switch(envelope, setting.on, released);
        }
        for (lfo, setting) in self.lfos.iter_mut().zip(&config.lfos) {
            lfo.set_rate(setting.lfo.rate_hz, self.sample_rate);
        }
    }

    /// Releases every envelope from where it is.
    pub(crate) fn release(&mut self) {
        for envelope in &mut self.envelopes {
            envelope.note_off();
        }
    }

    /// Stops every envelope at once and silently.
    pub(crate) fn reset(&mut self) {
        for envelope in &mut self.envelopes {
            envelope.reset();
        }
    }

    /// Takes note of which envelopes feed the level, from the slots as they are and as they are
    /// set. Done once per segment: the routing changes slowly, and looking costs a pass over the slots.
    pub(crate) fn refresh_feeds(&mut self, config: &VoiceConfig) {
        self.level_feeds = self.router.envelopes_to(&config.slots, Target::Level);
    }

    /// What keeps the voice sounding: the envelopes routed to the level, or nothing.
    pub(crate) fn level_feed(&self, config: &VoiceConfig) -> LevelFeed {
        // An envelope that is off and has finished feeds nothing; one that is off but still
        // releasing (it was just removed) still does, until it is done.
        let mut feeding = self
            .level_feeds
            .iter()
            .zip(&self.envelopes)
            .zip(&config.envelopes)
            .filter(|((feeds, envelope), setting)| **feeds && (setting.on || !envelope.is_idle()))
            .peekable();
        if feeding.peek().is_none() {
            return LevelFeed::Gate;
        }
        LevelFeed::Envelopes {
            running: feeding.any(|((_, envelope), _)| !envelope.is_idle()),
        }
    }

    /// The next white noise sample, −1 to 1.
    pub(crate) fn noise(&mut self) -> f32 {
        self.noise.next()
    }

    /// The most the slots, the glide and the drift can raise the pitch, in semitones.
    pub(crate) fn pitch_reach(&self, config: &VoiceConfig) -> f32 {
        self.router.pitch_reach(&config.slots) + self.glide.reach() + self.drift.reach(config.drift)
    }

    /// How far the drift has moved each copy's pitch, in cents.
    pub(crate) const fn drift_cents(&self) -> [f32; MAX_COPIES] {
        self.drift.cents()
    }

    /// Moves the pitch from the note's own frequency (`from_hz`) to `to_hz`, at once or over
    /// `samples`: a legato note taking the voice.
    pub(crate) fn glide_to(&mut self, (from_hz, to_hz): (f32, f32), samples: Option<f32>) {
        self.glide.aim(12.0 * log2f(to_hz / from_hz), samples);
    }

    /// Moves the envelopes, the LFOs and the slots one sample, and gives what the slots add to
    /// each target. `rate` is how far an amount glides each sample.
    pub(crate) fn step(&mut self, config: &VoiceConfig, velocity: f32, (sine, rate): (&[f32], f32)) -> Offsets {
        let mut values = [0.0; SOURCE_COUNT];
        let envelope_sources = Source::ALL.iter().skip(1);
        for ((envelope, setting), source) in self.envelopes.iter_mut().zip(&config.envelopes).zip(envelope_sources) {
            // An envelope that was just switched off runs out its release instead of stepping to 0.
            if setting.on || !envelope.is_idle() {
                set(&mut values, *source, envelope.next_sample());
            }
        }
        let age = self.age_seconds;
        self.age_seconds += 1.0 / self.sample_rate;
        let lfo_sources = Source::ALL.iter().skip(1 + EG_COUNT);
        for ((lfo, setting), source) in self.lfos.iter_mut().zip(&config.lfos).zip(lfo_sources) {
            if setting.on {
                set(
                    &mut values,
                    *source,
                    faded(
                        lfo.next(setting.lfo.shape, sine, &mut self.noise),
                        setting.lfo.fade_seconds,
                        age,
                    ),
                );
            }
        }
        set(&mut values, Source::Velocity, velocity);
        set(&mut values, Source::Key, self.key);
        set(&mut values, Source::Random, self.random);
        let mut offsets = self.router.step(&config.slots, rate, &Sources { values });
        offsets.pitch_semitones += self.glide.next();
        self.drift.step(config.drift, rate);
        offsets.cutoff_octaves += self.drift.cutoff();
        offsets
    }
}

/// An LFO's value after its fade-in: it comes in linearly over `fade_seconds` from the note's start.
fn faded(value: f32, fade_seconds: f32, age_seconds: f32) -> f32 {
    if fade_seconds > 0.0 {
        value * (age_seconds / fade_seconds).min(1.0)
    } else {
        value
    }
}

fn set(values: &mut [f32; SOURCE_COUNT], source: Source, value: f32) {
    if let Some(slot) = values.get_mut(source.index()) {
        *slot = value;
    }
}
