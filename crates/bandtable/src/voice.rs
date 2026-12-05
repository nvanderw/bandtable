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

use crate::band::Band;
use crate::envelope::Adsr;
use crate::event_queue::NoteKey;
use crate::filter::{Coefficients, FilterConfig, FilterMode, MIN_CUTOFF_HZ, StereoFilter};
use crate::finish::{level_and_balance, mix_noise};
use crate::live::Live;
use crate::movers::{Inputs, Movers};
pub(crate) use crate::note::NoteParams;
use crate::note::Pending;
use crate::oscillator::MAX_MORPH;
use crate::patch::{PatchId, PatchTable, SMOOTHING_SECONDS};
use crate::unison::{Bank, HIGHEST_COPY_RATIO};
use crate::voice_config::VoiceConfig;
use crate::wavetable::{Fade, TableSet, Wavetables};

/// The frequency key tracking is measured from: middle C, in hertz.
const MIDDLE_C_HZ: f32 = 261.625_56;

/// How many samples apart the pitch of a note with a pitch route is applied (a power of two minus one).
const PITCH_PERIOD_MASK: u8 = 3;

/// One voice of the pool.
#[derive(Clone, Debug)]
pub(crate) struct Voice {
    sample_rate: f32,
    /// The note's oscillators: one, or the copies of a unison.
    bank: Bank,
    amplitude: Adsr,
    morph_envelope: Adsr,
    filter_envelope: Adsr,
    filter: StereoFilter,
    /// The note's distance from middle C in octaves, for key tracking.
    key_octaves: f32,
    /// The LFOs, the noise and the modulation slots.
    movers: Movers,
    /// The note's own frequency in hertz.
    base_hz: f32,
    /// The wavetable the note reads, and the switch to another while one runs.
    band: Band,
    /// Counts samples, to apply a pitch route's pitch every few.
    ticks: u8,
    /// How many notes the voice has started.
    starts: u32,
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
            filter: StereoFilter::default(),
            key_octaves: 0.0,
            movers: Movers::new(sample_rate),
            base_hz: 0.0,
            band: Band::at(0),
            ticks: 0,
            starts: 0,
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
        self.movers.set_rates(config);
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
        self.band = Band::at(if config.unison.copies > 1 {
            params.reach_table_index.unwrap_or(params.table_index)
        } else {
            params.table_index
        });
        self.velocity = params.velocity;
        self.patch = params.patch;
        self.adopt(&config, patches.version(params.patch));
        // A new note starts at its settings; only later changes glide.
        self.live = Live::at(&config);
        // The number of copies is read at the note's start, so changing it never clicks a note
        // that sounds; the detune and the spread glide.
        self.bank.start(&config.unison, params.frequency_hz);
        self.base_hz = params.frequency_hz;
        self.starts = self.starts.wrapping_add(1);
        self.key_octaves = log2f(params.frequency_hz.max(MIN_CUTOFF_HZ) / MIDDLE_C_HZ);
        self.movers.start((params.seed, params.key.0), &config, self.key_octaves);
        self.amplitude.note_on();
        self.morph_envelope.reset();
        self.morph_envelope.note_on();
        self.filter_envelope.reset();
        self.filter_envelope.note_on();
        self.filter.reset();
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
        self.follow_band(tables.current, &config);
        for (out_left, out_right) in left.iter_mut().zip(right.iter_mut()) {
            let starts = self.starts;
            if !self.keep_sounding(patches, &mut config) {
                return;
            }
            if self.starts != starts {
                // A stolen note has begun: its table is checked at once, not at the next segment.
                self.follow_band(tables.current, &config);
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

    /// Keeps the wavetable one the note can use without a harmonic passing Nyquist, once per
    /// segment: the table for the highest frequency the note can reach (its own, its highest
    /// copy, and what the pitch routes can add). A table with fewer harmonics is taken at once; a
    /// brighter one only when the note would still fit it with a margin. The voice crossfades
    /// between the two tables, reading both, as the kernel switch does.
    fn follow_band(&mut self, tables: &Wavetables, config: &VoiceConfig) {
        let copies = if self.bank.is_unison() { HIGHEST_COPY_RATIO } else { 1.0 };
        let reach_hz = self.base_hz * copies * exp2f(self.movers.pitch_reach(&config.slots) / 12.0);
        self.band.follow(tables, reach_hz, self.sample_rate);
    }

    /// One sample of the note, left and right, its live settings moved one step toward `config`'s.
    fn next_sample(&mut self, tables: &Wavetables, fade: Option<&Fade<'_>>, config: &VoiceConfig) -> [f32; 2] {
        self.live.glide(config, self.smoothing);
        self.bank.follow(self.live.unison_detune_cents, self.live.unison_spread);
        let levels = [
            self.amplitude.next_sample(),
            self.morph_envelope.next_sample(),
            self.filter_envelope.next_sample(),
        ];
        let inputs = Inputs {
            envelopes: levels,
            velocity: self.velocity,
        };
        let moved = self.movers.step(config, inputs, (tables.sine(), self.smoothing));
        let (offsets, live) = (moved.offsets, self.live);
        if self.ticks & PITCH_PERIOD_MASK == 0 {
            self.bank.set_pitch(offsets.pitch_semitones);
        }
        self.ticks = self.ticks.wrapping_add(1);
        let lfo = moved.lfo1 * live.lfo_depth;
        let morph = (live.morph + live.morph_depth * levels[1] + lfo + offsets.wavetable).clamp(0.0, MAX_MORPH);
        let shape = (morph, (live.pulse_width + offsets.pulse_width).clamp(0.05, 0.95));
        let [left, right] = self.bank.next((tables, fade), self.band.read(), shape);
        self.band.advance();
        let noise = (live.noise + offsets.noise).clamp(0.0, 1.0);
        let [left, right] = if noise > 0.0 {
            mix_noise([left, right], noise, self.movers.noise())
        } else {
            [left, right]
        };
        let [left, right] = if config.filter.mode == FilterMode::Off {
            // Cleared, so a filter switched on during the note starts without stale ringing.
            self.filter.reset();
            [left, right]
        } else {
            self.filtered(
                [left, right],
                (levels[2], offsets.cutoff_octaves, offsets.resonance),
                &config.filter,
            )
        };
        let gain = self.velocity * (1.0 + offsets.level).clamp(0.0, 1.0);
        level_and_balance([left, right], levels[0], gain, offsets.pan)
    }

    /// The two channels through the filter. The cutoff is summed in octaves (its setting, then
    /// the key, the velocity, the envelope and the modulation slots) and converted to hertz once
    /// per sample, and both channels use the one set of coefficients. A voice with one copy has
    /// one signal: it is filtered once. `moved` is the envelope's level and what the slots add to
    /// the cutoff, in octaves, and to the resonance.
    fn filtered(&mut self, [left, right]: [f32; 2], moved: (f32, f32, f32), filter: &FilterConfig) -> [f32; 2] {
        let (envelope_level, cutoff_octaves, resonance) = moved;
        let octaves = filter.key_track * self.key_octaves
            + filter.velocity_octaves * self.velocity
            + filter.envelope_octaves * envelope_level
            + cutoff_octaves;
        let cutoff_hz = self.live.filter_cutoff_hz * exp2f(octaves);
        let coefficients = Coefficients::new(cutoff_hz, self.live.filter_resonance + resonance, self.sample_rate);
        self.filter
            .process([left, right], &coefficients, filter.mode, self.bank.is_unison())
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
    use crate::modulation::{SLOT_COUNT, SlotConfig, Source, Target};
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
            seed: 1,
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
        assert_eq!(Some(voice.band.index()), stolen.reach_table_index);
        // And the reverse: copies at the steal, none at the start.
        let mut single = patch;
        single.voice.unison.copies = 1;
        voice.steal(params(3, 1300.0, &tables), 2, &table);
        table.set(PatchId::FIRST, single);
        render(&mut voice, &tables, &table, 200);
        assert_eq!(voice.band.index(), stolen.table_index);
    }

    /// A patch table whose patch plays `routes` on a bright saw wave, with `noise` mixed in.
    fn routed(routes: &[(Source, f32, Target)], noise: f32) -> PatchTable {
        let mut voice = VoiceConfig {
            morph: 3.0,
            morph_depth: 0.0,
            lfo_depth: 0.0,
            noise,
            ..VoiceConfig::default()
        };
        for (slot, (source, amount, target)) in voice.slots.iter_mut().zip(routes) {
            *slot = SlotConfig {
                source: *source,
                amount: *amount,
                target: *target,
            };
        }
        PatchTable::new(Patch {
            voice,
            ..Patch::default()
        })
    }

    /// A note's first stretch under a patch table, with the noise seed `seed`.
    fn play(table: &PatchTable, (key, seed): (u32, u32), frequency_hz: f32, count: usize) -> Vec<f32> {
        let tables = Wavetables::default();
        let mut voice = Voice::new(table.get(PatchId::FIRST).voice, RATE);
        voice.start(
            NoteParams {
                seed,
                ..params(key, frequency_hz, &tables)
            },
            0,
            table,
        );
        render(&mut voice, &tables, table, count)
    }

    #[test]
    fn noise_depends_on_the_seed_and_the_key_alone() {
        let table = routed(&[], 1.0);
        let same = play(&table, (3, 9), 220.0, 400);
        assert_eq!(same, play(&table, (3, 9), 220.0, 400));
        assert_ne!(same, play(&table, (3, 10), 220.0, 400), "another seed");
        assert_ne!(same, play(&table, (4, 9), 220.0, 400), "another key");
        // With the noise at 1 the oscillator is gone: it is the noise's own level, about 0.5 peak.
        assert!(same.iter().skip(100).any(|sample| sample.abs() > 0.05));
    }

    #[test]
    fn a_slot_with_no_source_or_an_amount_of_zero_changes_nothing_bit_for_bit() {
        let plain = play(&routed(&[], 0.0), (1, 1), 330.0, 1500);
        for route in [
            (Source::None, 0.9, Target::Cutoff),
            (Source::Lfo1, 0.0, Target::Pitch),
            (Source::FilterEnvelope, 0.0, Target::Level),
        ] {
            let with = play(&routed(&[route], 0.0), (1, 1), 330.0, 1500);
            assert_eq!(
                plain.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
                with.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn whatever_the_routes_the_output_stays_finite_and_bounded() {
        mt_proptest::check!(
            "voice_routes_bounded",
            |source| source.vec_of(SLOT_COUNT, SLOT_COUNT, |s| (
                s.usize_in(0, 8),
                s.i32_in(-1000, 1000),
                s.usize_in(0, 7)
            )),
            |routes| {
                let routes: Vec<(Source, f32, Target)> = routes
                    .iter()
                    .map(|(source, amount, target)| {
                        (
                            Source::from_value(f32::from(u8::try_from(*source).unwrap_or(0))),
                            f32::from(i16::try_from(*amount).unwrap_or(0)) / 1000.0,
                            Target::from_value(f32::from(u8::try_from(*target).unwrap_or(0))),
                        )
                    })
                    .collect();
                let out = play(&routed(&routes, 0.3), (2, 5), 440.0, 1500);
                out.iter().all(|sample| sample.is_finite() && sample.abs() < 20.0)
            }
        );
    }

    #[test]
    fn the_table_follows_the_pitch_a_route_can_reach() {
        let tables = Wavetables::default();
        let table = routed(&[(Source::Velocity, 0.5, Target::Pitch)], 0.0);
        let mut voice = Voice::new(table.get(PatchId::FIRST).voice, RATE);
        let note = params(1, 1000.0, &tables);
        voice.start(note, 0, &table);
        assert_eq!(voice.band.index(), note.table_index);
        render(&mut voice, &tables, &table, 10);
        // 0.5 of 24 semitones is an octave: the table is the one for 2 kHz.
        assert_eq!(Some(voice.band.index()), tables.table_index_for(2000.0, RATE));
        render(&mut voice, &tables, &table, 200);
        assert!(!voice.band.is_switching(), "the switch is over");
    }

    #[test]
    fn a_reach_past_nyquist_takes_the_poorest_table() {
        let tables = Wavetables::default();
        // 1.5 kHz at 8 kHz, raised by 24 semitones (a factor of four), is 6 kHz: past Nyquist (4 kHz).
        let table = routed(&[(Source::Velocity, 1.0, Target::Pitch)], 0.0);
        let mut voice = Voice::new(table.get(PatchId::FIRST).voice, RATE);
        voice.start(params(1, 1500.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 10);
        assert_eq!(voice.band.index(), 0);
    }

    #[test]
    fn a_pitch_route_moves_the_pitch_and_does_not_alias_at_the_top() {
        // A velocity of 1 with an amount of one half is an octave up: 1.7 kHz becomes 3.4 kHz.
        let up = play(&routed(&[(Source::Velocity, 0.5, Target::Pitch)], 0.0), (1, 1), 1700.0, 2400);
        let plain = play(&routed(&[], 0.0), (1, 1), 3400.0, 2400);
        let crossings = |samples: &[f32]| {
            samples
                .windows(2)
                .skip(200)
                .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
                .count()
        };
        assert!(
            crossings(&up).abs_diff(crossings(&plain)) <= 1,
            "{} vs {}",
            crossings(&up),
            crossings(&plain)
        );
    }

    #[test]
    fn switching_tables_makes_no_larger_a_step_than_the_note_already_has() {
        let tables = Wavetables::default();
        let plain = routed(&[], 0.0);
        let mut table = plain;
        let mut voice = Voice::new(plain.get(PatchId::FIRST).voice, RATE);
        voice.start(params(1, 200.0, &tables), 0, &plain);
        let before = render(&mut voice, &tables, &table, 600);
        let mut patch = table.get(PatchId::FIRST);
        patch.voice.slots[0] = SlotConfig {
            source: Source::Velocity,
            amount: 1.0,
            target: Target::Pitch,
        };
        table.set(PatchId::FIRST, patch);
        let during = render(&mut voice, &tables, &table, 600);
        let step = |samples: &[f32]| {
            samples
                .windows(2)
                .skip(5)
                .map(|pair| (pair[1] - pair[0]).abs())
                .fold(0.0_f32, f32::max)
        };
        // The pitch rises two octaves in a glide, so the note's own steps grow with it; the
        // tables' blend must not add a click on top of that.
        assert!(step(&during) < step(&before) * 4.5, "{} vs {}", step(&during), step(&before));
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
