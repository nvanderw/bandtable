//! What moves a voice's settings besides its envelopes: two LFOs, the note's noise, and the
//! modulation slots that route sources to targets (`modulation.rs`).

use crate::lfo::Lfo;
use crate::modulation::{SLOT_COUNT, SlotConfig};
use crate::noise::Noise;
use crate::router::{Offsets, Router, Sources};
use crate::voice_config::VoiceConfig;

/// How much of a uniform noise sample is mixed in at a noise amount of 1: its peak is 0.5.
pub(crate) const NOISE_GAIN: f32 = 0.5;

/// What one sample of the movers gives the voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moved {
    /// What the slots add to each target.
    pub(crate) offsets: Offsets,
    /// LFO 1, −1 to 1, for its built-in route to the wavetable position.
    pub(crate) lfo1: f32,
}

/// The envelope levels and the note's own values the sources are made from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs {
    /// The loudness, wavetable and filter envelopes, 0 to 1.
    pub(crate) envelopes: [f32; 3],
    /// The velocity, 0 to 1.
    pub(crate) velocity: f32,
}

/// The LFOs, noise and routing of one voice.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Movers {
    lfo1: Lfo,
    lfo2: Lfo,
    noise: Noise,
    router: Router,
    sample_rate: f32,
    /// The key source: octaves from middle C divided by 4, from −1 to 1.
    key: f32,
    /// A value drawn once for the note.
    random: f32,
    /// Seconds since the note started, for LFO 2's fade-in.
    age_seconds: f32,
}

impl Movers {
    pub(crate) const fn new(sample_rate: f32) -> Self {
        Self {
            lfo1: Lfo::new(),
            lfo2: Lfo::new(),
            noise: Noise::unseeded(),
            router: Router::new(),
            sample_rate,
            key: 0.0,
            random: 0.0,
            age_seconds: 0.0,
        }
    }

    /// Starts a note: the generator is seeded from the synth's seed and the note's key alone, the
    /// LFOs restart, and the slots take their settings.
    pub(crate) fn start(&mut self, (seed, key): (u32, u32), config: &VoiceConfig, key_octaves: f32) {
        self.noise = Noise::new(seed, key);
        self.lfo1.start(&mut self.noise);
        self.lfo2.start(&mut self.noise);
        self.random = self.noise.next();
        self.router.start(&config.slots);
        self.set_rates(config);
        self.key = (key_octaves / 4.0).clamp(-1.0, 1.0);
        self.age_seconds = 0.0;
    }

    /// Takes the LFOs' rates (their phase is continuous, so nothing jumps).
    pub(crate) fn set_rates(&mut self, config: &VoiceConfig) {
        self.lfo1.set_rate(config.lfo_rate_hz, self.sample_rate);
        self.lfo2.set_rate(config.lfo2.rate_hz, self.sample_rate);
    }

    /// The next white noise sample, −1 to 1.
    pub(crate) fn noise(&mut self) -> f32 {
        self.noise.next()
    }

    /// The most the slots can raise the pitch, in semitones.
    pub(crate) fn pitch_reach(&self, slots: &[SlotConfig; SLOT_COUNT]) -> f32 {
        self.router.pitch_reach(slots)
    }

    /// Moves the LFOs and the slots one sample. `rate` is how far an amount glides each sample.
    pub(crate) fn step(&mut self, config: &VoiceConfig, inputs: Inputs, (sine, rate): (&[f32], f32)) -> Moved {
        let lfo1 = self.lfo1.next(config.lfo_shape, sine, &mut self.noise);
        let fade = config.lfo2.fade_seconds;
        let fade_gain = if fade > 0.0 { (self.age_seconds / fade).min(1.0) } else { 1.0 };
        self.age_seconds += 1.0 / self.sample_rate;
        let lfo2 = self.lfo2.next(config.lfo2.shape, sine, &mut self.noise) * fade_gain;
        let [loudness, wavetable, filter] = inputs.envelopes;
        let sources = Sources {
            loudness,
            wavetable,
            filter,
            lfo1,
            lfo2,
            velocity: inputs.velocity,
            key: self.key,
            random: self.random,
        };
        Moved {
            offsets: self.router.step(&config.slots, rate, &sources),
            lfo1,
        }
    }
}
