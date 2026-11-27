//! One voice: an oscillator, an amplitude envelope, a morph envelope with depth, and an LFO on
//! the morph position.
//!
//! A voice plays its note with the settings of the note's patch, read from the synth's patch
//! table while it renders, so a patch changed while the note sounds is heard at once
//! (plans/player.md, P.7):
//!
//! - the wavetable position, the envelope depth and the LFO depth glide to their new values over
//!   about [`SMOOTHING_SECONDS`], so a slider never clicks;
//! - the LFO rate changes at once (its phase is continuous, so nothing jumps);
//! - the envelopes take new times from their next stage, and a held note glides to a new
//!   sustain level (`Adsr::configure`).

use crate::envelope::{Adsr, AdsrConfig};
use crate::event_queue::NoteKey;
use crate::oscillator::{MAX_MORPH, Oscillator, lookup};
use crate::patch::{PatchId, PatchTable, SMOOTHING_SECONDS};
use crate::wavetable::{Fade, TableSet, Wavetables};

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

/// A gently bright organ-like tone: sine to triangle, brighter at the attack.
pub const DEFAULT_VOICE: VoiceConfig = VoiceConfig {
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
};

impl Default for VoiceConfig {
    /// [`DEFAULT_VOICE`].
    fn default() -> Self {
        DEFAULT_VOICE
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

/// The settings a voice plays with now, gliding toward its patch's.
#[derive(Clone, Copy, Debug, Default)]
struct Live {
    morph: f32,
    morph_depth: f32,
    lfo_depth: f32,
}

/// One voice of the pool.
#[derive(Clone, Debug)]
pub(crate) struct Voice {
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
    /// The version of the patch the envelopes and the LFO rate were last taken from.
    version: u32,
    live: Live,
    /// How far the live settings move toward their targets each sample (a one-pole smoother).
    smoothing: f32,
    key: Option<NoteKey>,
    released: bool,
    age: u64,
    pending: Option<Pending>,
}

impl Voice {
    pub(crate) fn new(config: VoiceConfig, sample_rate: f32) -> Self {
        Self {
            sample_rate,
            oscillator: Oscillator::new(),
            amplitude: Adsr::new(config.amplitude, sample_rate),
            morph_envelope: Adsr::new(config.morph_envelope, sample_rate),
            lfo_phase: 0.0,
            lfo_increment: f64::from(config.lfo_rate_hz) / f64::from(sample_rate),
            table_index: 0,
            velocity: 0.0,
            patch: PatchId::FIRST,
            version: 0,
            live: Live::default(),
            smoothing: (1.0 / (SMOOTHING_SECONDS * sample_rate)).clamp(0.0, 1.0),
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

    /// Takes the envelopes' times and the LFO rate from `config`, as of `version`.
    fn adopt(&mut self, config: &VoiceConfig, version: u32) {
        self.amplitude.configure(config.amplitude, self.sample_rate);
        self.morph_envelope
            .configure(config.morph_envelope, self.sample_rate);
        self.lfo_increment = f64::from(config.lfo_rate_hz) / f64::from(self.sample_rate);
        self.version = version;
    }

    /// Starts a note on this voice with its patch's sound, from the current envelope level (no
    /// click if it still rings).
    pub(crate) fn start(&mut self, params: NoteParams, age: u64, patches: &PatchTable) {
        let config = patches.get(params.patch).voice;
        self.key = Some(params.key);
        self.released = false;
        self.age = age;
        self.pending = None;
        self.table_index = params.table_index;
        self.velocity = params.velocity;
        self.patch = params.patch;
        self.adopt(&config, patches.version(params.patch));
        // A new note starts at its settings; only later changes glide.
        self.live = Live {
            morph: config.morph,
            morph_depth: config.morph_depth,
            lfo_depth: config.lfo_depth,
        };
        self.oscillator.reset();
        self.oscillator
            .set_frequency(params.frequency_hz, self.sample_rate);
        self.lfo_phase = 0.0;
        self.amplitude.note_on();
        self.morph_envelope.reset();
        self.morph_envelope.note_on();
    }

    /// Takes the voice for a new note: the sounding note fades out over its patch's steal fade,
    /// then the new one starts.
    pub(crate) fn steal(&mut self, params: NoteParams, age: u64, patches: &PatchTable) {
        let fade = patches.get(self.patch).voice.steal_fade_seconds;
        self.key = Some(params.key);
        self.released = false;
        self.age = age;
        self.pending = Some(Pending {
            params,
            age,
            released: false,
        });
        self.amplitude.release_over(fade * self.sample_rate);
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

    /// Adds this voice's next `out.len()` samples to `out`, with its patch's current settings.
    pub(crate) fn render_add<'a>(
        &mut self,
        out: &mut [f32],
        tables: impl Into<TableSet<'a>>,
        patches: &PatchTable,
    ) {
        let tables = tables.into();
        let mut fade = tables.leaving;
        let mut config = patches.get(self.patch).voice;
        for slot in out {
            if !self.keep_sounding(patches, &mut config) {
                return;
            }
            self.follow(patches, &config);
            *slot += self.next_sample(tables.current, fade.as_mut(), &config);
        }
    }

    /// Whether the voice still sounds this sample. When its note has faded out, the note that
    /// stole it starts (with its own patch's sound, written to `config`); if there is none, the
    /// voice frees itself.
    fn keep_sounding(&mut self, patches: &PatchTable, config: &mut VoiceConfig) -> bool {
        if self.key.is_none() {
            return false;
        }
        if !self.amplitude.is_idle() {
            return true;
        }
        if self.begin_pending(patches) {
            *config = patches.get(self.patch).voice;
            return true;
        }
        self.key = None;
        false
    }

    /// Takes the patch's new envelope times and LFO rate, if it changed since they were taken.
    fn follow(&mut self, patches: &PatchTable, config: &VoiceConfig) {
        let version = patches.version(self.patch);
        if version != self.version {
            self.adopt(config, version);
        }
    }

    /// One sample of the note, its live settings moved one step toward `config`'s.
    fn next_sample(
        &mut self,
        tables: &Wavetables,
        fade: Option<&mut Fade<'_>>,
        config: &VoiceConfig,
    ) -> f32 {
        let live = &mut self.live;
        live.morph += (config.morph - live.morph) * self.smoothing;
        live.morph_depth += (config.morph_depth - live.morph_depth) * self.smoothing;
        live.lfo_depth += (config.lfo_depth - live.lfo_depth) * self.smoothing;
        let level = self.amplitude.next_sample();
        let morph_level = self.morph_envelope.next_sample();
        let lfo = lookup(tables.sine(), self.lfo_phase) * live.lfo_depth;
        self.lfo_phase += self.lfo_increment;
        if self.lfo_phase >= 1.0 {
            self.lfo_phase -= 1.0;
        }
        let morph = (live.morph + live.morph_depth * morph_level + lfo).clamp(0.0, MAX_MORPH);
        let sample = match fade {
            Some(fade) => {
                self.oscillator
                    .next_sample_fading(tables, fade, (self.table_index, morph))
            }
            None => self.oscillator.next_sample(tables, self.table_index, morph),
        };
        sample * level * self.velocity
    }

    /// Starts the note that stole this voice, if there is one. `true` if one started.
    fn begin_pending(&mut self, patches: &PatchTable) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        self.start(pending.params, pending.age, patches);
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
    use crate::patch::Patch;

    const RATE: f32 = 8000.0;

    fn patches() -> PatchTable {
        PatchTable::new(Patch {
            voice: VoiceConfig {
                lfo_depth: 0.0,
                ..VoiceConfig::default()
            },
            ..Patch::default()
        })
    }

    fn voice() -> (Voice, Wavetables, PatchTable) {
        let table = patches();
        (
            Voice::new(table.get(PatchId::FIRST).voice, RATE),
            Wavetables::default(),
            table,
        )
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

    fn render(
        voice: &mut Voice,
        tables: &Wavetables,
        table: &PatchTable,
        count: usize,
    ) -> Vec<f32> {
        let mut out = vec![0.0; count];
        voice.render_add(&mut out, tables, table);
        out
    }

    #[test]
    fn a_free_voice_adds_nothing() {
        let (mut voice, tables, table) = voice();
        assert!(voice.is_free());
        assert!(
            render(&mut voice, &tables, &table, 100)
                .iter()
                .all(|s| *s == 0.0)
        );
    }

    #[test]
    fn a_started_voice_sounds_and_a_released_one_falls_silent_and_frees_itself() {
        let (mut voice, tables, table) = voice();
        voice.start(params(1, 440.0, &tables), 0, &table);
        assert!(
            render(&mut voice, &tables, &table, 2000)
                .iter()
                .any(|s| s.abs() > 0.05)
        );
        voice.release();
        assert!(voice.is_released());
        render(&mut voice, &tables, &table, 4000);
        assert!(voice.is_free());
        assert!(
            render(&mut voice, &tables, &table, 100)
                .iter()
                .all(|s| *s == 0.0)
        );
    }

    #[test]
    fn a_stolen_voice_fades_in_two_milliseconds_then_plays_the_new_note() {
        let (mut voice, tables, table) = voice();
        voice.start(params(1, 440.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 2000);
        voice.steal(params(2, 880.0, &tables), 1, &table);
        assert_eq!(voice.key(), Some(NoteKey(2)));
        // 2 ms at 8 kHz is 16 samples: by then the old note is gone and the new one has begun.
        let after = render(&mut voice, &tables, &table, 400);
        assert!(after[..16].iter().all(|s| s.abs() < 1.0));
        assert!(after.iter().skip(40).any(|s| s.abs() > 0.01));
        assert_eq!(voice.age(), 1);
    }

    #[test]
    fn releasing_a_pending_note_makes_it_short() {
        let (mut voice, tables, table) = voice();
        voice.start(params(1, 440.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 500);
        voice.steal(params(2, 440.0, &tables), 1, &table);
        voice.release();
        render(&mut voice, &tables, &table, 8000);
        assert!(voice.is_free());
    }

    #[test]
    fn velocity_scales_the_output() {
        let (mut loud, tables, table) = voice();
        let (mut quiet, _, _) = voice();
        loud.start(params(1, 440.0, &tables), 0, &table);
        quiet.start(
            NoteParams {
                velocity: 0.25,
                ..params(1, 440.0, &tables)
            },
            0,
            &table,
        );
        let a = render(&mut loud, &tables, &table, 600);
        let b = render(&mut quiet, &tables, &table, 600);
        assert!(a.iter().zip(&b).all(|(x, y)| (x * 0.25 - y).abs() < 1e-6));
    }

    #[test]
    fn a_wavetable_change_while_a_note_sounds_glides_without_a_jump() {
        let (mut voice, tables, mut table) = voice();
        let steady = Patch {
            voice: VoiceConfig {
                morph_depth: 0.0,
                amplitude: AdsrConfig::GATE,
                ..table.get(PatchId::FIRST).voice
            },
            ..table.get(PatchId::FIRST)
        };
        table.set(PatchId::FIRST, steady);
        voice.start(params(1, 200.0, &tables), 0, &table);
        let before = render(&mut voice, &tables, &table, 800);
        let saw = Patch {
            voice: VoiceConfig {
                morph: 3.0,
                ..steady.voice
            },
            ..steady
        };
        table.set(PatchId::FIRST, saw);
        // The position moves toward the saw a little every sample, never in one step: at most
        // the smoothing coefficient times the remaining distance.
        let largest_step = (3.0 - steady.voice.morph) * voice.smoothing;
        let mut positions = Vec::new();
        for _ in 0..800 {
            positions.push(voice.live.morph);
            render(&mut voice, &tables, &table, 1);
        }
        assert!(
            (positions[0] - steady.voice.morph).abs() < 1e-6,
            "no jump at the change"
        );
        assert!(positions.windows(2).all(|pair| {
            let step = pair[1] - pair[0];
            (0.0..=largest_step + 1e-6).contains(&step)
        }));
        assert!((positions.last().unwrap() - 3.0).abs() < 1e-3, "it arrives");
        // And the new shape is heard: a saw differs from the sine-ish start.
        let after = render(&mut voice, &tables, &table, 400);
        assert!(
            before[..400]
                .iter()
                .zip(&after)
                .any(|(a, b)| (a - b).abs() > 0.1)
        );
    }

    #[test]
    fn a_new_release_time_shortens_a_held_note_s_release() {
        let (mut long, tables, table) = voice();
        let (mut short, _, mut quick) = voice();
        long.start(params(1, 440.0, &tables), 0, &table);
        short.start(params(1, 440.0, &tables), 0, &quick);
        render(&mut long, &tables, &table, 1000);
        render(&mut short, &tables, &quick, 1000);
        // While the note is held, its patch's release becomes 10 ms.
        let mut fast = quick.get(PatchId::FIRST);
        fast.voice.amplitude.release_seconds = 0.01;
        quick.set(PatchId::FIRST, fast);
        render(&mut short, &tables, &quick, 10);
        long.release();
        short.release();
        // 50 ms later the default 250 ms release still sounds; the 10 ms one is over.
        render(&mut long, &tables, &table, 400);
        render(&mut short, &tables, &quick, 400);
        assert!(!long.is_free());
        assert!(short.is_free());
    }
}
