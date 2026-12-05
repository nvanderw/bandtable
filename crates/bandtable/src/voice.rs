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

use libm::{exp2f, log2f};

use crate::envelope::Adsr;
use crate::event_queue::NoteKey;
use crate::filter::{Coefficients, FilterConfig, FilterMode, MIN_CUTOFF_HZ, Svf};
use crate::oscillator::{MAX_MORPH, lookup};
use crate::patch::{PatchId, PatchTable, SMOOTHING_SECONDS};
use crate::unison::Bank;
use crate::voice_config::VoiceConfig;
use crate::wavetable::{Fade, TableSet, Wavetables};

/// The frequency key tracking is measured from: middle C, in hertz.
const MIDDLE_C_HZ: f32 = 261.625_56;

/// What a voice needs to start a note.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoteParams {
    pub(crate) key: NoteKey,
    /// The table for the note's own frequency.
    pub(crate) table_index: usize,
    /// The table for the note's highest copy, used when the note has a unison when it starts.
    pub(crate) reach_table_index: Option<usize>,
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
    filter_cutoff_hz: f32,
    filter_resonance: f32,
    pulse_width: f32,
    unison_detune_cents: f32,
    unison_spread: f32,
}

/// One voice of the pool.
#[derive(Clone, Debug)]
pub(crate) struct Voice {
    sample_rate: f32,
    /// The note's oscillators: one, or the copies of a unison.
    bank: Bank,
    amplitude: Adsr,
    morph_envelope: Adsr,
    filter_envelope: Adsr,
    /// The filter's state for the left channel (the only one of a voice with one copy).
    filter: Svf,
    /// The filter's state for the right channel of a voice with copies; the coefficients are shared.
    filter_right: Svf,
    /// The note's distance from middle C in octaves, for key tracking.
    key_octaves: f32,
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
            bank: Bank::new(sample_rate),
            amplitude: Adsr::new(config.amplitude, sample_rate),
            morph_envelope: Adsr::new(config.morph_envelope, sample_rate),
            filter_envelope: Adsr::new(config.filter.envelope, sample_rate),
            filter: Svf::default(),
            filter_right: Svf::default(),
            key_octaves: 0.0,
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
        self.morph_envelope.configure(config.morph_envelope, self.sample_rate);
        self.filter_envelope.configure(config.filter.envelope, self.sample_rate);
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
        self.table_index = if config.unison.copies > 1 {
            params.reach_table_index.unwrap_or(params.table_index)
        } else {
            params.table_index
        };
        self.velocity = params.velocity;
        self.patch = params.patch;
        self.adopt(&config, patches.version(params.patch));
        // A new note starts at its settings; only later changes glide.
        self.live = Live {
            morph: config.morph,
            morph_depth: config.morph_depth,
            lfo_depth: config.lfo_depth,
            filter_cutoff_hz: config.filter.cutoff_hz,
            filter_resonance: config.filter.resonance,
            pulse_width: config.pulse_width,
            unison_detune_cents: config.unison.detune_cents,
            unison_spread: config.unison.spread,
        };
        // The number of copies is read at the note's start, so changing it never clicks a note
        // that sounds; the detune and the spread glide.
        self.bank.start(&config.unison, params.frequency_hz);
        self.lfo_phase = 0.0;
        self.amplitude.note_on();
        self.morph_envelope.reset();
        self.morph_envelope.note_on();
        self.filter_envelope.reset();
        self.filter_envelope.note_on();
        self.filter.reset();
        self.filter_right.reset();
        self.key_octaves = log2f(params.frequency_hz.max(MIN_CUTOFF_HZ) / MIDDLE_C_HZ);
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
            self.filter_envelope.note_off();
        }
    }

    /// Stops at once.
    pub(crate) const fn reset(&mut self) {
        self.key = None;
        self.released = false;
        self.pending = None;
        self.amplitude.reset();
        self.morph_envelope.reset();
        self.filter_envelope.reset();
    }

    /// Adds this voice's next samples to `left` and `right` (of the same length), with its patch's
    /// current settings. A voice with one copy adds the same sample to both.
    pub(crate) fn render_add<'a>(
        &mut self,
        (left, right): (&mut [f32], &mut [f32]),
        tables: impl Into<TableSet<'a>>,
        patches: &PatchTable,
    ) {
        let tables = tables.into();
        let mut fade = tables.leaving;
        let mut config = patches.get(self.patch).voice;
        for (out_left, out_right) in left.iter_mut().zip(right.iter_mut()) {
            if !self.keep_sounding(patches, &mut config) {
                return;
            }
            self.follow(patches, &config);
            let [sample_left, sample_right] = self.next_sample(tables.current, fade.as_ref(), &config);
            if let Some(fade) = fade.as_mut() {
                fade.advance();
            }
            *out_left += sample_left;
            *out_right += sample_right;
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

    /// Moves the live settings one step toward `config`'s.
    fn glide(&mut self, config: &VoiceConfig) {
        let (live, rate) = (&mut self.live, self.smoothing);
        live.morph += (config.morph - live.morph) * rate;
        live.morph_depth += (config.morph_depth - live.morph_depth) * rate;
        live.lfo_depth += (config.lfo_depth - live.lfo_depth) * rate;
        live.filter_cutoff_hz += (config.filter.cutoff_hz - live.filter_cutoff_hz) * rate;
        live.filter_resonance += (config.filter.resonance - live.filter_resonance) * rate;
        live.pulse_width += (config.pulse_width - live.pulse_width) * rate;
        live.unison_detune_cents += (config.unison.detune_cents - live.unison_detune_cents) * rate;
        live.unison_spread += (config.unison.spread - live.unison_spread) * rate;
        self.bank.follow(live.unison_detune_cents, live.unison_spread);
    }

    /// One sample of the note, left and right, its live settings moved one step toward `config`'s.
    fn next_sample(&mut self, tables: &Wavetables, fade: Option<&Fade<'_>>, config: &VoiceConfig) -> [f32; 2] {
        self.glide(config);
        let live = &self.live;
        let level = self.amplitude.next_sample();
        let morph_level = self.morph_envelope.next_sample();
        let filter_level = self.filter_envelope.next_sample();
        let lfo = lookup(tables.sine(), self.lfo_phase) * live.lfo_depth;
        self.lfo_phase += self.lfo_increment;
        if self.lfo_phase >= 1.0 {
            self.lfo_phase -= 1.0;
        }
        let morph = (live.morph + live.morph_depth * morph_level + lfo).clamp(0.0, MAX_MORPH);
        let shape = (morph, live.pulse_width);
        let [left, right] = self.bank.next(tables, fade, self.table_index, shape);
        let [left, right] = if config.filter.mode == FilterMode::Off {
            // Cleared, so a filter switched on during the note starts without stale ringing.
            self.filter.reset();
            self.filter_right.reset();
            [left, right]
        } else {
            self.filtered([left, right], filter_level, &config.filter)
        };
        [left * level * self.velocity, right * level * self.velocity]
    }

    /// The two channels through the filter. The cutoff is summed in octaves (its setting, then
    /// the key, the velocity and the envelope) and converted to hertz once per sample, and both
    /// channels use the one set of coefficients. A voice with one copy has one signal: it is
    /// filtered once.
    fn filtered(&mut self, [left, right]: [f32; 2], envelope_level: f32, filter: &FilterConfig) -> [f32; 2] {
        let octaves = filter.key_track * self.key_octaves
            + filter.velocity_octaves * self.velocity
            + filter.envelope_octaves * envelope_level;
        let cutoff_hz = self.live.filter_cutoff_hz * exp2f(octaves);
        let coefficients = Coefficients::new(cutoff_hz, self.live.filter_resonance, self.sample_rate);
        let left = self.filter.process(left, &coefficients, filter.mode);
        if self.bank.is_unison() {
            [left, self.filter_right.process(right, &coefficients, filter.mode)]
        } else {
            [left, left]
        }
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
    use crate::envelope::AdsrConfig;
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
            reach_table_index: tables.table_index_for(frequency_hz * 1.03, RATE),
            frequency_hz,
            velocity: 1.0,
            patch: PatchId::FIRST,
        }
    }

    /// The left and right channels of a block.
    fn render_stereo(voice: &mut Voice, tables: &Wavetables, table: &PatchTable, count: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut left, mut right) = (vec![0.0; count], vec![0.0; count]);
        voice.render_add((&mut left, &mut right), tables, table);
        (left, right)
    }

    fn render(voice: &mut Voice, tables: &Wavetables, table: &PatchTable, count: usize) -> Vec<f32> {
        render_stereo(voice, tables, table, count).0
    }

    /// A patch table whose patch has a filter of this mode and cutoff, on a bright saw wave.
    fn filtered(mode: FilterMode, cutoff_hz: f32) -> PatchTable {
        let mut base = VoiceConfig {
            morph: 3.0,
            morph_depth: 0.0,
            lfo_depth: 0.0,
            ..VoiceConfig::default()
        };
        base.filter.mode = mode;
        base.filter.cutoff_hz = cutoff_hz;
        PatchTable::new(Patch {
            voice: base,
            ..Patch::default()
        })
    }

    /// The root-mean-square of a note's first half second through a filter.
    fn rms_through(table: &PatchTable, frequency_hz: f32) -> f32 {
        let tables = Wavetables::default();
        let mut voice = Voice::new(table.get(PatchId::FIRST).voice, RATE);
        voice.start(params(1, frequency_hz, &tables), 0, table);
        let out = render(&mut voice, &tables, table, 4000);
        let energy: f32 = out.iter().skip(1000).map(|sample| sample * sample).sum();
        libm::sqrtf(energy / 3000.0)
    }

    #[test]
    fn a_low_pass_darkens_a_note_and_a_high_pass_thins_it() {
        let open = rms_through(&filtered(FilterMode::Off, 20_000.0), 200.0);
        let low_pass = rms_through(&filtered(FilterMode::LowPass, 150.0), 1000.0);
        let high_pass = rms_through(&filtered(FilterMode::HighPass, 3000.0), 200.0);
        assert!(open > 0.05);
        assert!(
            low_pass < open * 0.2,
            "a 1 kHz saw through a 150 Hz low-pass: {low_pass} vs {open}"
        );
        assert!(
            high_pass < open * 0.5,
            "a 200 Hz saw through a 3 kHz high-pass: {high_pass} vs {open}"
        );
    }

    #[test]
    fn a_cutoff_moved_while_a_note_sounds_glides_there() {
        let tables = Wavetables::default();
        let mut table = filtered(FilterMode::LowPass, 3000.0);
        let mut voice = Voice::new(table.get(PatchId::FIRST).voice, RATE);
        voice.start(params(1, 220.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 100);
        let mut moved = table.get(PatchId::FIRST);
        moved.voice.filter.cutoff_hz = 300.0;
        table.set(PatchId::FIRST, moved);
        render(&mut voice, &tables, &table, 1);
        let step = 3000.0 + (300.0 - 3000.0) * voice.smoothing;
        assert!(
            (voice.live.filter_cutoff_hz - step).abs() < 1.0,
            "{}",
            voice.live.filter_cutoff_hz
        );
        render(&mut voice, &tables, &table, 1000);
        assert!((voice.live.filter_cutoff_hz - 300.0).abs() < 1.0);
    }

    #[test]
    fn key_tracking_moves_the_cutoff_with_the_note_and_velocity_with_the_velocity() {
        let tables = Wavetables::default();
        let mut table = filtered(FilterMode::LowPass, 500.0);
        let mut patch = table.get(PatchId::FIRST);
        patch.voice.filter.key_track = 1.0;
        patch.voice.filter.velocity_octaves = 2.0;
        table.set(PatchId::FIRST, patch);
        let mut voice = Voice::new(patch.voice, RATE);
        voice.start(params(1, 523.251_13, &tables), 0, &table);
        assert!(
            (voice.key_octaves - 1.0).abs() < 1e-4,
            "an octave above middle C: {}",
            voice.key_octaves
        );
        // The cutoff is 500 Hz, plus one octave of key tracking and two of velocity 1: 4 kHz.
        let config = patch.voice.filter;
        let octaves = config.key_track * voice.key_octaves + config.velocity_octaves * voice.velocity;
        assert!((exp2f(octaves) * 500.0 - 4000.0).abs() < 1.0);
    }

    #[test]
    fn a_stolen_note_takes_the_table_for_its_copies_as_the_patch_is_when_it_starts() {
        let tables = Wavetables::default();
        let mut table = patches();
        let mut voice = Voice::new(table.get(PatchId::FIRST).voice, RATE);
        voice.start(params(1, 440.0, &tables), 0, &table);
        // At 8 kHz, 1300 Hz still has three harmonics under Nyquist and a copy 3 % above has two.
        let stolen = params(2, 1300.0, &tables);
        assert_ne!(
            stolen.reach_table_index,
            Some(stolen.table_index),
            "the two tables differ for this note"
        );
        // The patch has no unison when the note is stolen for, and seven copies by the time it starts.
        voice.steal(stolen, 1, &table);
        let mut patch = table.get(PatchId::FIRST);
        patch.voice.unison.copies = 7;
        table.set(PatchId::FIRST, patch);
        render(&mut voice, &tables, &table, 200);
        assert_eq!(Some(voice.table_index), stolen.reach_table_index);
        // And the reverse: copies at the steal, none at the start.
        let mut single = patch;
        single.voice.unison.copies = 1;
        voice.steal(params(3, 1300.0, &tables), 2, &table);
        table.set(PatchId::FIRST, single);
        render(&mut voice, &tables, &table, 200);
        assert_eq!(voice.table_index, stolen.table_index);
    }

    #[test]
    fn a_free_voice_adds_nothing() {
        let (mut voice, tables, table) = voice();
        assert!(voice.is_free());
        assert!(render(&mut voice, &tables, &table, 100).iter().all(|s| *s == 0.0));
    }

    #[test]
    fn a_started_voice_sounds_and_a_released_one_falls_silent_and_frees_itself() {
        let (mut voice, tables, table) = voice();
        voice.start(params(1, 440.0, &tables), 0, &table);
        assert!(render(&mut voice, &tables, &table, 2000).iter().any(|s| s.abs() > 0.05));
        voice.release();
        assert!(voice.is_released());
        render(&mut voice, &tables, &table, 4000);
        assert!(voice.is_free());
        assert!(render(&mut voice, &tables, &table, 100).iter().all(|s| *s == 0.0));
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
        assert!((positions[0] - steady.voice.morph).abs() < 1e-6, "no jump at the change");
        assert!(positions.windows(2).all(|pair| {
            let step = pair[1] - pair[0];
            (0.0..=largest_step + 1e-6).contains(&step)
        }));
        assert!((positions.last().unwrap() - 3.0).abs() < 1e-3, "it arrives");
        // And the new shape is heard: a saw differs from the sine-ish start.
        let after = render(&mut voice, &tables, &table, 400);
        assert!(before[..400].iter().zip(&after).any(|(a, b)| (a - b).abs() > 0.1));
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
