//! One voice: an oscillator, an amplitude envelope, a morph envelope with depth, and an LFO on
//! the morph position.

use crate::envelope::{Adsr, AdsrConfig};
use crate::event_queue::NoteKey;
use crate::oscillator::{MAX_MORPH, Oscillator, lookup};
use crate::patch::PatchId;
use crate::wavetable::Wavetables;

/// The sound of a voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceConfig {
    /// The morph position when the morph envelope is at zero: 0 sine, 1 triangle, 2 square, 3 saw.
    pub morph: f32,
    /// How far the morph envelope (0 to 1) moves the position.
    pub morph_depth: f32,
    /// The shape of the morph envelope.
    pub morph_envelope: AdsrConfig,
    /// The morph LFO's rate in hertz.
    pub lfo_rate_hz: f32,
    /// How far the LFO (−1 to 1) moves the position.
    pub lfo_depth: f32,
    /// The loudness envelope.
    pub amplitude: AdsrConfig,
    /// The fade-out of a voice that is stolen, in seconds (2 ms avoids a click).
    pub steal_fade_seconds: f32,
}

impl Default for VoiceConfig {
    /// A gently bright organ-like tone: sine to triangle, brighter at the attack.
    fn default() -> Self {
        Self {
            morph: 0.4,
            morph_depth: 1.2,
            morph_envelope: AdsrConfig {
                attack_seconds: 0.005,
                decay_seconds: 0.35,
                sustain: 0.15,
                release_seconds: 0.2,
            },
            lfo_rate_hz: 5.0,
            lfo_depth: 0.0,
            amplitude: AdsrConfig {
                attack_seconds: 0.012,
                decay_seconds: 0.15,
                sustain: 0.75,
                release_seconds: 0.25,
            },
            steal_fade_seconds: 0.002,
        }
    }
}

/// What a voice needs to start a note.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoteParams {
    pub(crate) key: NoteKey,
    pub(crate) table_index: usize,
    pub(crate) frequency_hz: f32,
    pub(crate) velocity: f32,
    pub(crate) patch: PatchId,
}

/// A note waiting for the voice it stole to finish fading out.
#[derive(Clone, Copy, Debug)]
struct Pending {
    params: NoteParams,
    age: u64,
    released: bool,
}

/// One voice of the pool.
#[derive(Clone, Debug)]
pub(crate) struct Voice {
    config: VoiceConfig,
    sample_rate: f32,
    oscillator: Oscillator,
    amplitude: Adsr,
    morph_envelope: Adsr,
    lfo_phase: f64,
    lfo_increment: f64,
    table_index: usize,
    velocity: f32,
    /// The patch of the note that is sounding (while a stolen note fades, still the old one's).
    patch: PatchId,
    key: Option<NoteKey>,
    released: bool,
    age: u64,
    pending: Option<Pending>,
}

impl Voice {
    pub(crate) fn new(config: VoiceConfig, sample_rate: f32) -> Self {
        Self {
            config,
            sample_rate,
            oscillator: Oscillator::new(),
            amplitude: Adsr::new(config.amplitude, sample_rate),
            morph_envelope: Adsr::new(config.morph_envelope, sample_rate),
            lfo_phase: 0.0,
            lfo_increment: f64::from(config.lfo_rate_hz) / f64::from(sample_rate),
            table_index: 0,
            velocity: 0.0,
            patch: PatchId::FIRST,
            key: None,
            released: false,
            age: 0,
            pending: None,
        }
    }

    /// `true` if the voice holds no note at all.
    pub(crate) const fn is_free(&self) -> bool {
        self.key.is_none()
    }

    pub(crate) const fn key(&self) -> Option<NoteKey> {
        self.key
    }

    pub(crate) const fn is_released(&self) -> bool {
        self.released
    }

    pub(crate) const fn age(&self) -> u64 {
        self.age
    }

    /// The patch of the sound the voice is making now.
    pub(crate) const fn patch(&self) -> PatchId {
        self.patch
    }

    /// Starts a note on this voice, from the current envelope level (no click if it still rings).
    pub(crate) fn start(&mut self, params: NoteParams, age: u64) {
        self.key = Some(params.key);
        self.released = false;
        self.age = age;
        self.pending = None;
        self.table_index = params.table_index;
        self.velocity = params.velocity;
        self.patch = params.patch;
        self.oscillator.reset();
        self.oscillator
            .set_frequency(params.frequency_hz, self.sample_rate);
        self.lfo_phase = 0.0;
        self.amplitude.note_on();
        self.morph_envelope.reset();
        self.morph_envelope.note_on();
    }

    /// Takes the voice for a new note: the sounding note fades out over the steal fade, then
    /// the new one starts.
    pub(crate) fn steal(&mut self, params: NoteParams, age: u64) {
        self.key = Some(params.key);
        self.released = false;
        self.age = age;
        self.pending = Some(Pending {
            params,
            age,
            released: false,
        });
        self.amplitude
            .release_over(self.config.steal_fade_seconds * self.sample_rate);
    }

    /// Releases the note (or the pending note, if the voice is still fading out another).
    pub(crate) fn release(&mut self) {
        self.released = true;
        if let Some(pending) = self.pending.as_mut() {
            pending.released = true;
        } else {
            self.amplitude.note_off();
            self.morph_envelope.note_off();
        }
    }

    /// Stops at once.
    pub(crate) const fn reset(&mut self) {
        self.key = None;
        self.released = false;
        self.pending = None;
        self.amplitude.reset();
        self.morph_envelope.reset();
    }

    /// Adds this voice's next `out.len()` samples to `out`.
    pub(crate) fn render_add(&mut self, out: &mut [f32], tables: &Wavetables) {
        for slot in out {
            if self.key.is_none() {
                return;
            }
            if self.amplitude.is_idle() && !self.begin_pending() {
                self.key = None;
                return;
            }
            let level = self.amplitude.next_sample();
            let morph_level = self.morph_envelope.next_sample();
            let lfo = lookup(tables.sine(), self.lfo_phase) * self.config.lfo_depth;
            self.lfo_phase += self.lfo_increment;
            if self.lfo_phase >= 1.0 {
                self.lfo_phase -= 1.0;
            }
            let morph = (self.config.morph + self.config.morph_depth * morph_level + lfo)
                .clamp(0.0, MAX_MORPH);
            let sample = self.oscillator.next_sample(tables, self.table_index, morph);
            *slot += sample * level * self.velocity;
        }
    }

    /// Starts the note that stole this voice, if there is one. `true` if one started.
    fn begin_pending(&mut self) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        self.start(pending.params, pending.age);
        if pending.released {
            self.release();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    const RATE: f32 = 8000.0;

    fn voice() -> (Voice, Wavetables) {
        let config = VoiceConfig {
            lfo_depth: 0.0,
            ..VoiceConfig::default()
        };
        (Voice::new(config, RATE), Wavetables::new())
    }

    fn params(key: u32, frequency_hz: f32, tables: &Wavetables) -> NoteParams {
        NoteParams {
            key: NoteKey(key),
            table_index: tables.table_index_for(frequency_hz, RATE).unwrap(),
            frequency_hz,
            velocity: 1.0,
            patch: PatchId::FIRST,
        }
    }

    fn render(voice: &mut Voice, tables: &Wavetables, count: usize) -> Vec<f32> {
        let mut out = vec![0.0; count];
        voice.render_add(&mut out, tables);
        out
    }

    #[test]
    fn a_free_voice_adds_nothing() {
        let (mut voice, tables) = voice();
        assert!(voice.is_free());
        assert!(render(&mut voice, &tables, 100).iter().all(|s| *s == 0.0));
    }

    #[test]
    fn a_started_voice_sounds_and_a_released_one_falls_silent_and_frees_itself() {
        let (mut voice, tables) = voice();
        voice.start(params(1, 440.0, &tables), 0);
        assert!(
            render(&mut voice, &tables, 2000)
                .iter()
                .any(|s| s.abs() > 0.05)
        );
        voice.release();
        assert!(voice.is_released());
        render(&mut voice, &tables, 4000);
        assert!(voice.is_free());
        assert!(render(&mut voice, &tables, 100).iter().all(|s| *s == 0.0));
    }

    #[test]
    fn a_stolen_voice_fades_in_two_milliseconds_then_plays_the_new_note() {
        let (mut voice, tables) = voice();
        voice.start(params(1, 440.0, &tables), 0);
        render(&mut voice, &tables, 2000);
        voice.steal(params(2, 880.0, &tables), 1);
        assert_eq!(voice.key(), Some(NoteKey(2)));
        // 2 ms at 8 kHz is 16 samples: by then the old note is gone and the new one has begun.
        let after = render(&mut voice, &tables, 400);
        assert!(after[..16].iter().all(|s| s.abs() < 1.0));
        assert!(after.iter().skip(40).any(|s| s.abs() > 0.01));
        assert_eq!(voice.age(), 1);
    }

    #[test]
    fn releasing_a_pending_note_makes_it_short() {
        let (mut voice, tables) = voice();
        voice.start(params(1, 440.0, &tables), 0);
        render(&mut voice, &tables, 500);
        voice.steal(params(2, 440.0, &tables), 1);
        voice.release();
        render(&mut voice, &tables, 8000);
        assert!(voice.is_free());
    }

    #[test]
    fn velocity_scales_the_output() {
        let (mut loud, tables) = voice();
        let (mut quiet, _) = voice();
        loud.start(params(1, 440.0, &tables), 0);
        quiet.start(
            NoteParams {
                velocity: 0.25,
                ..params(1, 440.0, &tables)
            },
            0,
        );
        let a = render(&mut loud, &tables, 600);
        let b = render(&mut quiet, &tables, 600);
        assert!(a.iter().zip(&b).all(|(x, y)| (x * 0.25 - y).abs() < 1e-6));
    }
}
