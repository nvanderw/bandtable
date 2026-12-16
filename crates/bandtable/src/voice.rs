//! One voice: an oscillator, a filter, and the movers (envelopes, LFOs, modulation slots) that
//! shape its sound.
//!
//! A voice plays its note with the settings of the note's patch, read from the synth's patch
//! table while it renders, so a patch changed while the note sounds is heard at once
//! (plans/archive/player.md, P.7):
//!
//! - the wavetable position, the level and the other plain settings glide to their new values
//!   over about [`SMOOTHING_SECONDS`], so a slider never clicks;
//! - the LFO rates change at once (their phase is continuous, so nothing jumps);
//! - the envelopes take new times from their next stage, and a held note glides to a new
//!   sustain level (`Adsr::configure`).
//!
//! **What keeps a voice sounding.** The level is the sum of the level setting and what the slots
//! add to it, so the envelopes routed to the level are the voice's amplitude: it sounds until
//! the last of them has finished its release. With none routed, a note-off fades the voice out
//! over a few milliseconds instead (`fades.rs`). A stolen voice fades out over its patch's steal fade.

use libm::{exp2f, log2f};

use crate::band::Band;
use crate::cast::narrow;
use crate::event_queue::NoteKey;
use crate::fades::Fades;
use crate::filter::{Coefficients, FilterConfig, FilterMode, MIN_CUTOFF_HZ, StereoFilter};
use crate::finish::{level_and_balance, mix_noise};
use crate::fm::Fm;
use crate::live::Live;
use crate::movers::{LevelFeed, Movers};
pub(crate) use crate::note::NoteParams;
use crate::note::Pending;
use crate::oscillator::{MAX_MORPH, Wave};
use crate::patch::{PatchId, PatchTable, SMOOTHING_SECONDS};
use crate::unison::{Bank, HIGHEST_COPY_RATIO};
use crate::voice_config::VoiceConfig;
use crate::wavetable::{self, Fade, TableSet, Wavetables};

/// The frequency key tracking is measured from: middle C, in hertz, the pivot of the bass floor too.
const MIDDLE_C_HZ: f32 = narrow(wavetable::MIDDLE_C_HZ);

/// How many samples apart the pitch of a note with a pitch route is applied (a power of two minus one).
const PITCH_PERIOD_MASK: u8 = 3;

/// One voice of the pool.
#[derive(Clone, Debug)]
pub(crate) struct Voice {
    sample_rate: f32,
    /// The note's oscillators: one, or the copies of a unison.
    bank: Bank,
    filter: StereoFilter,
    /// The note's distance from middle C in octaves, for key tracking.
    key_octaves: f32,
    /// The envelopes, the LFOs, the noise and the modulation slots.
    movers: Movers,
    /// The gate and the steal fades.
    fades: Fades,
    /// The FM pair, which runs only while its level is above zero.
    fm: Fm,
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
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            bank: Bank::new(sample_rate),
            filter: StereoFilter::default(),
            key_octaves: 0.0,
            movers: Movers::new(sample_rate),
            fades: Fades::new(sample_rate),
            fm: Fm::new(sample_rate),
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

    /// The patch of the note that has taken the voice and waits for the old one to fade out, if any.
    pub(crate) fn waiting_patch(&self) -> Option<PatchId> {
        self.pending.map(|pending| pending.params.patch)
    }

    pub(crate) const fn age(&self) -> u64 {
        self.age
    }

    /// The patch of the sound the voice is making now.
    pub(crate) const fn patch(&self) -> PatchId {
        self.patch
    }

    /// Takes the envelopes' times and the LFO rates from `config`, as of `version`.
    fn adopt(&mut self, config: &VoiceConfig, version: u32) {
        self.movers.adopt(config, self.released);
        self.movers.refresh_feeds(config);
        self.version = version;
    }

    /// Starts a note on this voice with its patch's sound. The envelopes start from zero: a
    /// voice that was stolen has faded out, so nothing steps.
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
        self.movers.refresh_feeds(&config);
        self.fades.restart();
        self.fm.start();
        // So the first sample applies the pitch (and the FM pair's step) instead of the fourth.
        self.ticks = 0;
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
        self.fades.start_steal(fade * self.sample_rate);
    }

    /// Gives the voice's note to a legato note `key`: the pitch moves to `frequency_hz` at once, or
    /// over `glide_seconds`, and nothing starts again.
    pub(crate) fn retarget(&mut self, key: NoteKey, frequency_hz: f32, glide_seconds: Option<f32>) {
        self.key = Some(key);
        let samples = glide_seconds.map(|seconds| seconds * self.sample_rate);
        self.movers.glide_to((self.base_hz, frequency_hz), samples);
    }

    /// Releases the note (or the pending note, if the voice is still fading out another).
    pub(crate) fn release(&mut self) {
        self.released = true;
        if let Some(pending) = self.pending.as_mut() {
            pending.released = true;
        } else {
            self.movers.release();
        }
    }

    /// Stops at once.
    pub(crate) fn reset(&mut self) {
        self.key = None;
        self.released = false;
        self.pending = None;
        self.fades.restart();
        self.movers.reset();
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
        self.movers.refresh_feeds(&config);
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
        if !self.fades.finished(self.movers.level_feed(config), self.released) {
            return true;
        }
        if self.begin_pending(patches) {
            *config = patches.get(self.patch).voice;
            return true;
        }
        self.key = None;
        false
    }

    /// Takes the patch's new envelope times and LFO rates, if it changed since they were taken.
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
        let reach_hz = self.base_hz * copies * exp2f(self.movers.pitch_reach(config) / 12.0);
        self.band.follow(tables, reach_hz, self.sample_rate);
    }

    /// One sample of the note, left and right, its live settings moved one step toward `config`'s.
    fn next_sample(&mut self, tables: &Wavetables, fade: Option<&Fade<'_>>, config: &VoiceConfig) -> [f32; 2] {
        self.live.glide(config, self.smoothing);
        self.bank.follow(self.live.unison_detune_cents, self.live.unison_spread);
        let offsets = self.movers.step(config, self.velocity, (tables.sine(), self.smoothing));
        let live = self.live;
        if self.ticks & PITCH_PERIOD_MASK == 0 {
            self.bank.set_pitch(offsets.pitch_semitones);
            self.bank.set_drift(self.movers.drift_cents());
            let pitch = (self.base_hz, offsets.pitch_semitones);
            self.band.hear(tables, self.base_hz * exp2f(offsets.pitch_semitones / 12.0));
            self.fm
                .retune(pitch, (live.fm_level, live.fm_ratio), live.fm_index + offsets.fm_index);
        }
        self.ticks = self.ticks.wrapping_add(1);
        let morph = (live.morph + offsets.wavetable).clamp(0.0, MAX_MORPH);
        let width = (live.pulse_width + offsets.pulse_width).clamp(0.05, 0.95);
        let wave = Wave::new(config.family, morph, width).at(self.band.level());
        let [left, right] = self.bank.next((tables, fade), self.band.read(), wave);
        self.band.advance();
        let [left, right] = self.fm.mix([left, right], (live.fm_level, live.fm_ratio), tables.sine());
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
            self.filtered([left, right], (offsets.cutoff_octaves, offsets.resonance), &config.filter)
        };
        let level = (live.level + offsets.level).clamp(0.0, 1.0);
        let gated = self.movers.level_feed(config) == LevelFeed::Gate;
        let gain = self.velocity * self.fades.next(gated, self.released);
        level_and_balance([left, right], level, gain, offsets.pan)
    }

    /// The two channels through the filter. The cutoff is summed in octaves (its setting, then
    /// the key, the velocity and the modulation slots) and converted to hertz once per sample, and
    /// both channels use the one set of coefficients. A voice with one copy has one signal: it is
    /// filtered once. `moved` is what the slots add to the cutoff, in octaves, and to the resonance.
    fn filtered(&mut self, [left, right]: [f32; 2], moved: (f32, f32), filter: &FilterConfig) -> [f32; 2] {
        let (cutoff_octaves, resonance) = moved;
        let octaves = filter.key_track * self.key_octaves + filter.velocity_octaves * self.velocity + cutoff_octaves;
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
    use crate::fm::FmConfig;
    use crate::modulation::{SLOT_COUNT, SlotConfig, Source, Target};
    use crate::patch::Patch;

    const RATE: f32 = 8000.0;

    /// The default voice with its wavetable position still: only the envelope on the level.
    fn steady() -> VoiceConfig {
        VoiceConfig::plain(VoiceConfig::default().envelopes[0].adsr)
    }

    fn patches() -> PatchTable {
        PatchTable::new(Patch {
            voice: VoiceConfig::default(),
            ..Patch::default()
        })
    }

    fn voice() -> (Voice, Wavetables, PatchTable) {
        (Voice::new(RATE), Wavetables::default(), patches())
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
        let mut base = VoiceConfig { morph: 3.0, ..steady() };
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
        let mut voice = Voice::new(RATE);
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
        let mut voice = Voice::new(RATE);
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
        let mut voice = Voice::new(RATE);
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
        let mut voice = Voice::new(RATE);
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
            noise,
            ..steady()
        };
        // Slot 0 keeps the envelope on the level; the routes under test take the others.
        for (slot, (source, amount, target)) in voice.slots.iter_mut().skip(1).zip(routes) {
            *slot = SlotConfig::new(*source, *amount, *target);
        }
        PatchTable::new(Patch {
            voice,
            ..Patch::default()
        })
    }

    /// A note's first stretch under a patch table, with the noise seed `seed`. The wavetables are
    /// passed in: a property builds them once, not once per case.
    fn play(tables: &Wavetables, table: &PatchTable, (key, seed): (u32, u32), frequency_hz: f32, count: usize) -> Vec<f32> {
        let mut voice = Voice::new(RATE);
        voice.start(
            NoteParams {
                seed,
                ..params(key, frequency_hz, tables)
            },
            0,
            table,
        );
        render(&mut voice, tables, table, count)
    }

    #[test]
    fn noise_depends_on_the_seed_and_the_key_alone() {
        let (tables, table) = (Wavetables::default(), routed(&[], 1.0));
        let same = play(&tables, &table, (3, 9), 220.0, 400);
        assert_eq!(same, play(&tables, &table, (3, 9), 220.0, 400));
        assert_ne!(same, play(&tables, &table, (3, 10), 220.0, 400), "another seed");
        assert_ne!(same, play(&tables, &table, (4, 9), 220.0, 400), "another key");
        // With the noise at 1 the oscillator is gone: it is the noise's own level, about 0.5 peak.
        assert!(same.iter().skip(100).any(|sample| sample.abs() > 0.05));
    }

    #[test]
    fn a_slot_with_no_source_or_an_amount_of_zero_changes_nothing_bit_for_bit() {
        let tables = Wavetables::default();
        let plain = play(&tables, &routed(&[], 0.0), (1, 1), 330.0, 1500);
        for route in [
            (Source::None, 0.9, Target::Cutoff),
            (Source::Lfo1, 0.0, Target::Pitch),
            (Source::Eg2, 0.0, Target::Level),
        ] {
            let with = play(&tables, &routed(&[route], 0.0), (1, 1), 330.0, 1500);
            assert_eq!(
                plain.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
                with.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
            );
        }
    }

    /// A sample's size, a sample that is not finite counting as infinite.
    fn magnitude(sample: f32) -> f32 {
        if sample.is_finite() { sample.abs() } else { f32::INFINITY }
    }

    #[test]
    fn whatever_the_routes_the_output_stays_finite_and_bounded() {
        let tables = Wavetables::default();
        bandtable_proptest::check!(
            "voice_routes_bounded",
            |source| source.vec_of(SLOT_COUNT, SLOT_COUNT, |s| (
                s.usize_in(0, 11),
                s.i32_in(-1000, 1000),
                s.usize_in(0, 8)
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
                let out = play(&tables, &routed(&routes, 0.3), (2, 5), 440.0, 1500);
                // The search climbs the peak (plans/property-search.md, G.4); a NaN is a failure at once.
                let peak = out.iter().copied().map(magnitude).fold(0.0_f32, f32::max);
                bandtable_proptest::Scored {
                    score: f64::from(peak),
                    verdict: peak < 20.0,
                }
            }
        );
    }

    #[test]
    fn the_table_follows_the_pitch_a_route_can_reach() {
        let tables = Wavetables::default();
        let table = routed(&[(Source::Velocity, 0.5, Target::Pitch)], 0.0);
        let mut voice = Voice::new(RATE);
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
        let mut voice = Voice::new(RATE);
        voice.start(params(1, 1500.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 10);
        assert_eq!(voice.band.index(), 0);
    }

    #[test]
    fn a_pitch_route_moves_the_pitch_and_does_not_alias_at_the_top() {
        // A velocity of 1 with an amount of one half is an octave up: 1.7 kHz becomes 3.4 kHz.
        let tables = Wavetables::default();
        let up = play(
            &tables,
            &routed(&[(Source::Velocity, 0.5, Target::Pitch)], 0.0),
            (1, 1),
            1700.0,
            2400,
        );
        let plain = play(&tables, &routed(&[], 0.0), (1, 1), 3400.0, 2400);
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
        let mut voice = Voice::new(RATE);
        voice.start(params(1, 200.0, &tables), 0, &plain);
        let before = render(&mut voice, &tables, &table, 600);
        let mut patch = table.get(PatchId::FIRST);
        patch.voice.slots[1] = SlotConfig::new(Source::Velocity, 1.0, Target::Pitch);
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

    /// A patch table for a voice playing `config`.
    fn table_of(config: &VoiceConfig) -> PatchTable {
        PatchTable::new(Patch {
            voice: *config,
            ..Patch::default()
        })
    }

    #[test]
    fn a_voice_with_no_envelope_on_its_level_is_gated_off_in_a_few_milliseconds() {
        let mut config = VoiceConfig { level: 1.0, ..steady() };
        config.slots[0] = SlotConfig::EMPTY;
        let table = table_of(&config);
        let (mut voice, tables) = (Voice::new(RATE), Wavetables::default());
        voice.start(params(1, 440.0, &tables), 0, &table);
        // Held for as long as it is wanted: nothing moves its level.
        let held = render(&mut voice, &tables, &table, 8000);
        assert!(held.iter().skip(7000).any(|sample| sample.abs() > 0.05));
        assert!(!voice.is_free());
        voice.release();
        // 5 ms at 8 kHz is 40 samples.
        render(&mut voice, &tables, &table, 60);
        assert!(voice.is_free());
    }

    #[test]
    fn a_voice_whose_level_is_zero_with_nothing_routed_to_it_is_silent() {
        let mut config = steady();
        config.slots[0] = SlotConfig::EMPTY;
        let table = table_of(&config);
        let (mut voice, tables) = (Voice::new(RATE), Wavetables::default());
        voice.start(params(1, 440.0, &tables), 0, &table);
        assert!(render(&mut voice, &tables, &table, 2000).iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn a_voice_lasts_until_the_longest_envelope_on_its_level_has_finished() {
        let mut config = steady();
        config.envelopes[1].on = true;
        config.envelopes[1].adsr.release_seconds = 0.4;
        config.slots[2] = SlotConfig::new(Source::Eg2, 0.5, Target::Level);
        let table = table_of(&config);
        let (mut voice, tables) = (Voice::new(RATE), Wavetables::default());
        voice.start(params(1, 440.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 4000);
        voice.release();
        // Envelope 1 releases in 0.25 s (2000 samples), envelope 2 in 0.4 s (3200).
        render(&mut voice, &tables, &table, 2400);
        assert!(!voice.is_free(), "envelope 2 still runs");
        render(&mut voice, &tables, &table, 1200);
        assert!(voice.is_free());
    }

    #[test]
    fn a_fifth_of_an_envelope_moves_the_wavetable_a_fifth_as_far() {
        let mut full = steady();
        full.slots[1] = SlotConfig::new(Source::Eg1, 1.0, Target::Wavetable);
        let mut fifth = steady();
        fifth.slots[1] = SlotConfig::new(Source::Eg1, 0.2, Target::Wavetable);
        let tables = Wavetables::default();
        let positions = |config: VoiceConfig| {
            let table = table_of(&config);
            let mut voice = Voice::new(RATE);
            voice.start(params(1, 220.0, &tables), 0, &table);
            render(&mut voice, &tables, &table, 600);
            // The position the oscillator reads: the setting plus what the slot adds.
            let offsets = voice.movers.step(&config, 1.0, (tables.sine(), voice.smoothing));
            offsets.wavetable
        };
        let (big, small) = (positions(full), positions(fifth));
        assert!(big > 0.1 && (small - big * 0.2).abs() < 1e-4, "{big} vs {small}");
    }

    #[test]
    fn an_envelope_switched_on_while_a_note_is_held_starts_and_one_switched_off_stops() {
        let mut table = table_of(&steady());
        let (mut voice, tables) = (Voice::new(RATE), Wavetables::default());
        voice.start(params(1, 440.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 1000);
        let mut patch = table.get(PatchId::FIRST);
        patch.voice.envelopes[1].on = true;
        patch.voice.slots[2] = SlotConfig::new(Source::Eg2, 1.0, Target::Noise);
        table.set(PatchId::FIRST, patch);
        render(&mut voice, &tables, &table, 2000);
        let rate = voice.smoothing;
        let held = voice.movers.step(&patch.voice, 1.0, (tables.sine(), rate)).noise;
        // Envelope 2 started when it was switched on: it is partway down its decay to one half.
        assert!(held > 0.5 && held < 1.0, "{held}");
        patch.voice.envelopes[1].on = false;
        table.set(PatchId::FIRST, patch);
        // It releases rather than stepping to zero, and is gone once the release has run (0.2 s).
        render(&mut voice, &tables, &table, 10);
        let falling = voice.movers.step(&patch.voice, 1.0, (tables.sine(), rate)).noise;
        assert!(falling > 0.0 && falling < held, "{falling}");
        render(&mut voice, &tables, &table, 3000);
        let off = voice.movers.step(&patch.voice, 1.0, (tables.sine(), rate)).noise;
        assert!(off.abs() < f32::EPSILON, "{off}");
        assert!(!voice.is_free());
    }

    #[test]
    fn an_envelope_that_is_off_does_not_hold_the_level_so_the_voice_is_gated_instead() {
        let mut config = VoiceConfig { level: 1.0, ..steady() };
        config.envelopes[0].on = false;
        config.envelopes[1].on = false;
        config.slots[0] = SlotConfig::new(Source::Eg2, 1.0, Target::Level);
        let table = table_of(&config);
        let (mut voice, tables) = (Voice::new(RATE), Wavetables::default());
        voice.start(params(1, 440.0, &tables), 0, &table);
        assert!(
            render(&mut voice, &tables, &table, 2000)
                .iter()
                .any(|sample| sample.abs() > 0.05)
        );
        voice.release();
        render(&mut voice, &tables, &table, 100);
        assert!(voice.is_free());
    }

    #[test]
    fn drift_is_off_at_zero_and_wanders_every_copy_and_the_cutoff_otherwise() {
        let tables = Wavetables::default();
        let play_drift = |drift: f32| {
            let mut config = VoiceConfig {
                drift,
                morph: 3.0,
                ..steady()
            };
            config.unison.copies = 3;
            config.unison.detune_cents = 10.0;
            config.filter.mode = FilterMode::LowPass;
            config.filter.cutoff_hz = 1500.0;
            let table = table_of(&config);
            let mut voice = Voice::new(RATE);
            voice.start(params(1, 220.0, &tables), 0, &table);
            render(&mut voice, &tables, &table, 24_000)
        };
        let still = play_drift(0.0);
        assert_eq!(still, play_drift(0.0), "deterministic");
        let drifting = play_drift(1.0);
        assert_eq!(drifting, play_drift(1.0), "the same wander for the same note");
        assert_ne!(still, drifting);
        assert!(drifting.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn the_table_allows_for_the_drift_of_the_highest_copy() {
        let tables = Wavetables::default();
        let mut config = steady();
        config.unison.copies = 2;
        config.unison.detune_cents = 50.0;
        config.drift = 1.0;
        let table = table_of(&config);
        let mut voice = Voice::new(RATE);
        // At 8 kHz, find a note where the copy 50 cents up plus 6 cents of drift needs a poorer table
        // than the copy alone (the ratio 1.03 only allows for the detune): the band must be the poorer.
        let frequency_hz = 1_300.0;
        voice.start(params(1, frequency_hz, &tables), 0, &table);
        render(&mut voice, &tables, &table, 10);
        let reach = frequency_hz * 2.0_f32.powf((50.0 + 6.0) / 1200.0);
        assert_eq!(Some(voice.band.index()), tables.table_index_for(reach, RATE));
    }

    #[test]
    fn the_fm_pair_is_skipped_at_level_zero_and_its_index_follows_a_route() {
        let tables = Wavetables::default();
        let play_fm = |level: f32, route: Option<f32>| {
            let mut config = steady();
            config.fm = FmConfig {
                level,
                ratio: 2.0,
                index: 1.0,
            };
            if let Some(amount) = route {
                config.slots[1] = SlotConfig::new(Source::Eg1, amount, Target::FmIndex);
            }
            let table = table_of(&config);
            let mut voice = Voice::new(RATE);
            voice.start(params(1, 220.0, &tables), 0, &table);
            render(&mut voice, &tables, &table, 1500)
        };
        let off = play_fm(0.0, None);
        assert_eq!(
            off,
            play_fm(0.0, Some(1.0)),
            "an index route does nothing while the level is 0"
        );
        let plain = play_fm(1.0, None);
        assert_ne!(off, plain);
        assert_ne!(plain, play_fm(1.0, Some(0.5)), "the route moves the index");
    }

    #[test]
    fn the_fm_pair_sounds_from_the_first_sample_of_a_note() {
        let tables = Wavetables::default();
        let mut config = steady();
        config.fm = FmConfig {
            level: 1.0,
            ratio: 1.0,
            index: 0.0,
        };
        config.envelopes[0].adsr.attack_seconds = 0.001;
        let table = table_of(&config);
        let mut voice = Voice::new(RATE);
        // A voice that has already run a few samples, so its tick is not at its start.
        voice.start(params(1, 440.0, &tables), 0, &table);
        render(&mut voice, &tables, &table, 3);
        voice.start(params(2, 440.0, &tables), 1, &table);
        let first = render(&mut voice, &tables, &table, 8);
        // The carrier's phase after one sample is not zero, and the pair has a step from the start.
        assert!(first.iter().skip(1).take(4).all(|sample| sample.abs() > 0.0), "{first:?}");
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
                morph: 0.4,
                ..VoiceConfig::plain(AdsrConfig::GATE)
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
        fast.voice.envelopes[0].adsr.release_seconds = 0.01;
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
