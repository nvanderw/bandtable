//! Polyphonic wavetable synthesizer engine.

use alloc::vec;
use alloc::vec::Vec;

use super::config::{InvalidSynthConfig, SynthConfig};
use super::kernel_switch::KernelSwitch;
use crate::cast::{frames_to_f64, index_to_f64, narrow, seconds_to_frames};
use crate::effects::{EffectSettings, InvalidEffect, Rack, mix_into};
use crate::event_queue::{EventKind, EventQueue, QueueFull, SynthEvent};
use crate::limiter::Limiter;
use crate::mono::{Held, Mono};
use crate::oscillator::Wave;
use crate::patch::{InvalidPatch, Patch, PatchId, PatchTable, SMOOTHING_SECONDS};
use crate::reverb::{InvalidReverb, Reverb, ReverbSettings};
use crate::voice_pool::VoicePool;
use crate::wavetable::{Kernel, WaveFamily};

/// The longest stretch rendered in one piece; longer blocks are cut into pieces of this size, so
/// the scratch block can be allocated once.
const MAX_SEGMENT: usize = 128;

/// A polyphonic wavetable synthesizer with stereo output.
#[derive(Debug)]
pub struct Synth {
    sample_rate: f32,
    master_gain: f32,
    /// The seed of every note's noise.
    seed: u32,
    kernels: KernelSwitch,
    pool: VoicePool,
    queue: EventQueue,
    limiter: Limiter,
    reverb: Reverb,
    /// The chorus and the delay, with their buses and the tempo.
    rack: Rack,
    patches: PatchTable,
    /// The notes the mono patches hold.
    mono: Mono,
    /// One voice's left and right samples for the segment being rendered.
    scratch: (Vec<f32>, Vec<f32>),
    /// The frame at the start of the next block.
    frame: u64,
}

impl Synth {
    /// Builds a synth after validating `config` and `sample_rate`. This is the only place that
    /// allocates. Every patch starts centred, at unity gain, with `config.voice` as its sound.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidSynthConfig`] if `config` or `sample_rate` violates construction
    /// invariants.
    pub fn new(config: SynthConfig, sample_rate: f32) -> Result<Self, InvalidSynthConfig> {
        config.validate(sample_rate)?;
        let initial = Patch::with_voice(config.voice);
        Ok(Self {
            sample_rate,
            master_gain: config.master_gain,
            seed: config.seed,
            kernels: KernelSwitch::new(config.kernel, config.voice.family, sample_rate),
            pool: VoicePool::new(config.voices, sample_rate),
            queue: EventQueue::with_capacity(config.queue_capacity),
            limiter: Limiter::new(sample_rate),
            reverb: Reverb::new(sample_rate),
            rack: Rack::new(sample_rate, MAX_SEGMENT),
            patches: PatchTable::new(initial),
            mono: Mono::new(),
            scratch: (vec![0.0; MAX_SEGMENT], vec![0.0; MAX_SEGMENT]),
            frame: 0,
        })
    }

    /// A patch's settings.
    #[must_use]
    pub fn patch(&self, id: PatchId) -> Patch {
        self.patches.get(id)
    }

    /// Changes a patch. Notes already sounding with it follow at once: gain, pan, wavetable
    /// position and depths glide over a few milliseconds, the envelopes take new times from their
    /// next stage. Allocates nothing, except the first time a patch asks for a wave family that
    /// has not been built (then its storage, once: see [`WaveFamily`]).
    ///
    /// # Errors
    ///
    /// [`InvalidPatch`] for a setting out of range or not finite; nothing is changed.
    pub fn set_patch(&mut self, id: PatchId, patch: Patch) -> Result<(), InvalidPatch> {
        patch.validate()?;
        // The one place the control plane allocates after `new`: a wave family some patch asks for
        // for the first time gets its storage (and is then built over the render calls).
        self.kernels.require(patch.voice.family);
        self.patches.set(id, patch);
        Ok(())
    }

    /// The summation kernel the notes are being played with.
    #[must_use]
    pub const fn kernel(&self) -> Kernel {
        self.kernels.active()
    }

    /// Asks for another summation kernel (plans/archive/player.md, P.13). The tables are built in the
    /// background of the next render calls ([`super::BUILD_ROWS_PER_RENDER`] rows each), then the
    /// sound crossfades to them over 5 ms; [`Synth::kernel`] reports the switch when it is done. A
    /// request made during a build starts the build again. Allocates nothing.
    pub const fn set_kernel(&mut self, kernel: Kernel) {
        self.kernels.request(kernel);
    }

    /// The kernel last asked for, which [`Synth::kernel`] reaches once the build is done.
    #[must_use]
    pub const fn requested_kernel(&self) -> Kernel {
        self.kernels.requested()
    }

    /// The reverb's settings.
    #[must_use]
    pub const fn reverb(&self) -> ReverbSettings {
        self.reverb.settings()
    }

    /// Changes the reverb (plans/archive/player.md, P.8). Switching it on or off ramps in about 50 ms;
    /// a new size clears its tail. Allocates nothing.
    ///
    /// # Errors
    ///
    /// [`InvalidReverb`] for a setting out of range or not finite; nothing changes.
    pub fn set_reverb(&mut self, settings: ReverbSettings) -> Result<(), InvalidReverb> {
        self.reverb.set(settings)
    }

    /// The chorus's and the delay's settings.
    #[must_use]
    pub const fn effects(&self) -> EffectSettings {
        self.rack.settings()
    }

    /// Changes the chorus and the delay. Allocates nothing.
    ///
    /// # Errors
    ///
    /// [`InvalidEffect`] for a setting out of range; nothing changes.
    pub fn set_effects(&mut self, settings: EffectSettings) -> Result<(), InvalidEffect> {
        settings.validate()?;
        self.rack.set(settings);
        Ok(())
    }

    /// One cycle of the wavetable at position `morph` (0 sine to 3 saw), with the square played
    /// as a pulse of `pulse_width`, as `out.len()` samples from phase 0: what a control panel
    /// draws. A wave family not built yet is built first, at once (control plane: it allocates).
    ///
    /// It uses the table with up to 32 harmonics, enough to show each shape's corners without
    /// the ripple of hundreds of harmonics sampled at a few hundred points. (The table for a
    /// frequency of 1 at a sample rate of 64 is the largest whose harmonics stay at or below 32.)
    pub fn wave_preview(&mut self, family: WaveFamily, (morph, width): (f32, f32), out: &mut [f32]) {
        self.kernels.require(family);
        self.kernels.settle();
        self.kernels.wave_preview(Wave::new(family, morph, width), out);
    }

    /// Finishes every build of tables now (a wave family a patch has asked for, a switch of
    /// kernel) and crossfades to it at once. For a host that renders a whole piece and wants each
    /// family sounding from its first note; a live host lets the build run over the render calls.
    pub fn finish_builds(&mut self) {
        self.kernels.settle();
    }

    /// The sample rate in hertz.
    #[must_use]
    pub const fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// The frame that the next rendered sample has. Events are scheduled at absolute frames.
    #[must_use]
    pub const fn frame(&self) -> u64 {
        self.frame
    }

    /// The frame `seconds` from the next sample.
    #[must_use]
    pub fn frame_after(&self, seconds: f64) -> u64 {
        self.frame
            .saturating_add(seconds_to_frames(seconds, f64::from(self.sample_rate)))
    }

    /// The time of a frame in seconds since the synth started.
    #[must_use]
    pub fn seconds_at(&self, frame: u64) -> f64 {
        frames_to_f64(frame) / f64::from(self.sample_rate)
    }

    /// The maximum number of events the queue can hold.
    #[must_use]
    pub const fn queue_capacity(&self) -> usize {
        self.queue.capacity()
    }

    /// The number of events waiting.
    #[must_use]
    pub const fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The number of voices holding a note.
    #[must_use]
    pub fn active_voices(&self) -> usize {
        self.pool.active()
    }

    /// The voice pool, for observation.
    #[must_use]
    pub const fn pool(&self) -> &VoicePool {
        &self.pool
    }

    /// Schedules an event. An event in the past takes effect at the start of the next block.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] if the queue is at capacity; nothing is allocated.
    pub fn schedule(&mut self, event: SynthEvent) -> Result<(), QueueFull> {
        self.queue.push(event)
    }

    /// Atomically schedules a pair of events (e.g., a note-on and its note-off) or neither.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] if fewer than two slots are free; nothing is scheduled or allocated.
    pub fn schedule_pair(&mut self, events: [SynthEvent; 2]) -> Result<(), QueueFull> {
        self.queue.push_pair(events)
    }

    /// Drops every waiting event and stops every voice at once (the stop button).
    pub fn clear(&mut self) {
        self.queue.clear();
        self.mono.clear();
        self.pool.reset();
        self.limiter.reset();
        self.reverb.clear();
        self.rack.clear();
        // Nothing sounds, so the gains may jump to their settings without a click.
        self.patches.settle_gains();
    }

    /// Fills `left` and `right` with the next samples, applying events at their exact frames.
    /// Renders as many frames as the shorter of the two holds.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        self.kernels.advance_build();
        let block_start = self.frame;
        let block_end = block_start.saturating_add(u64::try_from(frames).unwrap_or(u64::MAX));
        let mut position = 0_usize;
        loop {
            let now = block_start.saturating_add(u64::try_from(position).unwrap_or(u64::MAX));
            self.apply_due(now);
            self.settle_mono();
            if position >= frames {
                break;
            }
            let segment_end_frame = self.queue.peek().map_or(block_end, |event| event.frame.min(block_end));
            let segment_length = usize::try_from(segment_end_frame.saturating_sub(now)).unwrap_or(frames);
            let end = position.saturating_add(segment_length.clamp(1, MAX_SEGMENT)).min(frames);
            if let (Some(left), Some(right)) = (left.get_mut(position..end), right.get_mut(position..end)) {
                self.render_segment(left, right);
            }
            position = end;
        }
        self.frame = block_end;
    }

    /// Applies every queued event due at or before `now`.
    fn apply_due(&mut self, now: u64) {
        while let Some(event) = self.queue.peek().copied().filter(|event| event.frame <= now) {
            self.queue.pop();
            self.apply(event.kind);
        }
    }

    /// Mixes the voices into one segment of at most [`MAX_SEGMENT`] frames, with no event inside
    /// it, then applies the master gain and the limiter.
    fn render_segment(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        let length = left.len();
        // Each patch's gains move toward their settings by this segment's share of the
        // smoothing time, and are ramped linearly across it.
        let fraction = narrow(index_to_f64(length) / f64::from(SMOOTHING_SECONDS * self.sample_rate));
        let ramps = self.patches.advance_gains(fraction);
        let (Some(scratch_left), Some(scratch_right)) = (self.scratch.0.get_mut(..length), self.scratch.1.get_mut(..length))
        else {
            return;
        };
        let step = 1.0 / narrow(index_to_f64(length));
        let tables = self.kernels.table_set();
        self.rack.begin(length);
        let rack = &mut self.rack;
        self.pool
            .render_each((scratch_left, scratch_right), (tables, &self.patches), |patch, samples| {
                let bus_ramps = ramps.get(patch.index()).copied().unwrap_or_default();
                let [(start, end), ..] = bus_ramps;
                mix_into((&mut *left, &mut *right), samples, (start, end, step));
                rack.send(samples, &bus_ramps, step);
            });
        self.kernels.advance_fade(length);
        // The chorus and the delay return into the dry mix, before the master gain.
        self.rack.add_returns(left, right);
        // Master gain, then the reverb, then the limiter, last (docs/synth.md).
        for (sample_left, sample_right) in left.iter_mut().zip(right.iter_mut()) {
            let wet = self
                .reverb
                .process([*sample_left * self.master_gain, *sample_right * self.master_gain]);
            [*sample_left, *sample_right] = self.limiter.process(wet);
        }
    }

    /// Settles the mono patches that had events at this frame: the newest note held sounds.
    fn settle_mono(&mut self) {
        if self.mono.is_dirty() {
            let context = (self.kernels.tables(), self.sample_rate, self.seed);
            self.mono.settle(&mut self.pool, &self.patches, context);
        }
    }

    fn apply(&mut self, kind: EventKind) {
        match kind {
            EventKind::NoteOn {
                key,
                frequency_hz,
                velocity,
                patch,
            } => {
                let held = Held {
                    key,
                    frequency_hz,
                    velocity,
                };
                let context = (self.kernels.tables(), self.sample_rate, self.seed);
                self.mono.note_on(&mut self.pool, &self.patches, context, (patch, held));
            }
            EventKind::NoteOff { key } => self.mono.note_off(&mut self.pool, &self.patches, key),
            EventKind::AllOff => self.mono.all_off(&mut self.pool),
            EventKind::Tempo { seconds_per_quarter } => self.rack.set_tempo(seconds_per_quarter),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::super::config::{NoteSpec, note_events};
    use super::*;
    use crate::envelope::{AdsrConfig, Curve};
    use crate::event_queue::NoteKey;
    use crate::limiter::THRESHOLD;
    use crate::voice_config::VoiceConfig;
    use crate::wavetable::Wavetables;

    const RATE: f32 = 8000.0;

    fn small() -> Synth {
        Synth::new(
            SynthConfig {
                voices: 4,
                queue_capacity: 16,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap()
    }

    fn on_patch(frame: u64, key: u32, frequency_hz: f32, patch: u32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOn {
                key: NoteKey(key),
                frequency_hz,
                velocity: 1.0,
                patch: PatchId::new(patch).unwrap(),
            },
        }
    }

    fn on(frame: u64, key: u32, frequency_hz: f32) -> SynthEvent {
        on_patch(frame, key, frequency_hz, 0)
    }

    fn off(frame: u64, key: u32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOff { key: NoteKey(key) },
        }
    }

    fn render_stereo(synth: &mut Synth, count: usize) -> (Vec<f32>, Vec<f32>) {
        let mut left = vec![0.0; count];
        let mut right = vec![0.0; count];
        synth.render(&mut left, &mut right);
        (left, right)
    }

    /// The left channel (with every patch centred, the right is the same).
    fn render(synth: &mut Synth, count: usize) -> Vec<f32> {
        render_stereo(synth, count).0
    }

    fn patch(index: u32) -> PatchId {
        PatchId::new(index).unwrap()
    }

    #[test]
    fn a_centred_patch_gives_identical_channels() {
        let mut synth = small();
        synth.schedule(on(0, 1, 440.0)).unwrap();
        let (left, right) = render_stereo(&mut synth, 400);
        assert!(left.iter().zip(&right).all(|(l, r)| l.to_bits() == r.to_bits()));
        assert!(left.iter().any(|s| s.abs() > 0.01));
    }

    #[test]
    fn a_hard_left_patch_leaves_the_right_silent() {
        let mut synth = small();
        let hard_left = Patch {
            gain: 1.0,
            pan: -1.0,
            ..Patch::default()
        };
        synth.set_patch(patch(3), hard_left).unwrap();
        synth.clear();
        synth.schedule(on_patch(0, 1, 440.0, 3)).unwrap();
        let (left, right) = render_stereo(&mut synth, 400);
        assert!(left.iter().any(|s| s.abs() > 0.01));
        assert!(right.iter().all(|s| s.abs() < 1e-6));
    }

    #[test]
    fn two_patches_place_two_notes_on_two_sides() {
        let mut synth = small();
        synth
            .set_patch(
                patch(1),
                Patch {
                    gain: 1.0,
                    pan: -1.0,
                    ..Patch::default()
                },
            )
            .unwrap();
        synth
            .set_patch(
                patch(2),
                Patch {
                    gain: 0.0,
                    pan: 1.0,
                    ..Patch::default()
                },
            )
            .unwrap();
        synth.clear();
        synth.schedule(on_patch(0, 1, 440.0, 1)).unwrap();
        synth.schedule(on_patch(0, 2, 660.0, 2)).unwrap();
        let (left, right) = render_stereo(&mut synth, 400);
        assert!(left.iter().any(|s| s.abs() > 0.01));
        assert!(right.iter().all(|s| s.abs() < 1e-6));
    }

    #[test]
    fn a_pan_change_while_a_note_sounds_glides_instead_of_jumping() {
        let mut synth = small();
        synth.schedule(on(0, 1, 200.0)).unwrap();
        let (before, _) = render_stereo(&mut synth, 2000);
        synth
            .set_patch(
                patch(0),
                Patch {
                    gain: 1.0,
                    pan: 1.0,
                    ..Patch::default()
                },
            )
            .unwrap();
        let (after, _) = render_stereo(&mut synth, 2000);
        let level = |samples: &[f32]| samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        let early = level(&after[..8]);
        assert!(early > 0.5 * level(&before[1900..]), "faded too fast: {early}");
        assert!(level(&after[1500..]) < 1e-4, "did not reach the right");
    }

    #[test]
    fn invalid_patch_settings_are_refused_and_change_nothing() {
        let mut synth = small();
        let bad = Patch {
            gain: f32::NAN,
            pan: 0.0,
            ..Patch::default()
        };
        assert_eq!(synth.set_patch(patch(1), bad), Err(InvalidPatch));
        assert_eq!(synth.patch(patch(1)), Patch::default());
    }

    #[test]
    fn silence_until_the_note_starts_and_events_apply_at_their_exact_frame() {
        let mut synth = small();
        synth.schedule(on(100, 1, 440.0)).unwrap();
        let out = render(&mut synth, 300);
        assert!(out[..100].iter().all(|s| *s == 0.0));
        assert!(out[101..160].iter().any(|s| s.abs() > 0.0));
        assert_eq!(synth.frame(), 300);
    }

    #[test]
    fn the_result_does_not_depend_on_how_the_blocks_are_cut() {
        let events = [on(10, 1, 440.0), on(333, 2, 660.0), off(700, 1), off(1200, 2)];
        let mut whole = small();
        let mut cut = small();
        for event in events {
            whole.schedule(event).unwrap();
            cut.schedule(event).unwrap();
        }
        let expected = render(&mut whole, 2000);
        let mut got = Vec::new();
        for size in [1, 7, 128, 5, 500, 359, 1000] {
            got.extend(render(&mut cut, size));
        }
        got.truncate(2000);
        assert_eq!(&expected[..got.len()], &got[..]);
    }

    #[test]
    fn the_note_off_ends_the_sound() {
        let mut synth = small();
        let note = NoteSpec {
            key: NoteKey(1),
            frequency_hz: 440.0,
            velocity: 1.0,
            patch: PatchId::FIRST,
        };
        for event in note_events(note, 0, 800) {
            synth.schedule(event).unwrap();
        }
        render(&mut synth, 800 + 4000);
        assert_eq!(synth.active_voices(), 0);
        assert!(render(&mut synth, 100).iter().all(|s| *s == 0.0));
    }

    #[test]
    fn a_frequency_at_or_above_nyquist_is_silent() {
        let mut synth = small();
        synth.schedule(on(0, 1, 4000.0)).unwrap();
        synth.schedule(on(0, 2, 9000.0)).unwrap();
        synth.schedule(on(0, 3, 0.0)).unwrap();
        assert!(render(&mut synth, 500).iter().all(|s| *s == 0.0));
        assert_eq!(synth.active_voices(), 0);
    }

    #[test]
    fn output_stays_in_range_and_a_full_queue_is_an_error() {
        let config = SynthConfig {
            voices: 16,
            queue_capacity: 3,
            master_gain: 40.0,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, RATE).unwrap();
        for key in 0..3 {
            synth.schedule(on(0, key, 200.0)).unwrap();
        }
        assert_eq!(synth.schedule(on(0, 9, 200.0)), Err(QueueFull));
        let out = render(&mut synth, 2000);
        assert!(out.iter().all(|s| s.abs() <= THRESHOLD + 1e-5));
        assert!(out.iter().any(|s| s.abs() > 0.85));
    }

    #[test]
    fn many_loud_voices_are_turned_down_instead_of_flat_topped() {
        let config = SynthConfig {
            voices: 16,
            queue_capacity: 32,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, RATE).unwrap();
        for key in 0..16 {
            synth
                .schedule(on(0, key, 200.0 + f32::from(u8::try_from(key).unwrap_or(0))))
                .unwrap();
        }
        let out = render(&mut synth, 4000);
        assert!(out.iter().all(|s| s.abs() <= THRESHOLD + 1e-5));
        assert!(out.iter().any(|s| s.abs() > 0.8));
        let at_ceiling = out.iter().filter(|s| s.abs() > THRESHOLD - 1e-3).count();
        assert!(at_ceiling < 40, "{at_ceiling} samples sit at the ceiling");
    }

    #[test]
    fn clear_stops_everything_at_once() {
        let mut synth = small();
        synth.schedule(on(0, 1, 440.0)).unwrap();
        synth.schedule(off(100_000, 1)).unwrap();
        render(&mut synth, 500);
        synth.clear();
        assert_eq!(synth.queued(), 0);
        assert_eq!(synth.active_voices(), 0);
        assert!(render(&mut synth, 100).iter().all(|s| *s == 0.0));
    }

    /// A noisy note (key 7, patch 0) in a synth of `voices` voices whose first voices are held by
    /// silent notes (patch 1, which has no gain), with the noise seed `seed`.
    fn noisy_note(voices: usize, silent_notes: u32, seed: u32) -> Vec<f32> {
        let mut synth = Synth::new(
            SynthConfig {
                voices,
                queue_capacity: 16,
                seed,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap();
        let mut noisy = synth.patch(patch(0));
        noisy.voice.noise = 1.0;
        synth.set_patch(patch(0), noisy).unwrap();
        let silent = Patch {
            gain: 0.0,
            ..synth.patch(patch(1))
        };
        synth.set_patch(patch(1), silent).unwrap();
        // Settles the gains, so the silent patch is silent from the first sample.
        synth.clear();
        for key in 0..silent_notes {
            synth.schedule(on_patch(0, 100_u32.saturating_add(key), 300.0, 1)).unwrap();
        }
        synth.schedule(on_patch(10, 7, 220.0, 0)).unwrap();
        render(&mut synth, 800)
    }

    #[test]
    fn the_same_seed_gives_the_same_noise_whatever_voice_a_note_lands_in_and_another_seed_does_not() {
        let alone = noisy_note(4, 0, 1);
        assert!(alone.iter().any(|sample| sample.abs() > 1e-3), "the note is audible");
        // The note lands in voice 0, voice 2 or, in a pool of two, still voice 1.
        for (voices, silent) in [(4, 2), (2, 1), (8, 5)] {
            let elsewhere = noisy_note(voices, silent, 1);
            let bits = |samples: &[f32]| samples.iter().map(|sample| sample.to_bits()).collect::<Vec<_>>();
            assert_eq!(
                bits(&alone),
                bits(&elsewhere),
                "{voices} voices, {silent} silent notes before it"
            );
        }
        assert_ne!(alone, noisy_note(4, 0, 2));
    }

    #[test]
    fn two_voices_on_one_pitch_are_two_notes() {
        let mut synth = small();
        synth.schedule(on(0, 1, 440.0)).unwrap();
        synth.schedule(on(0, 2, 440.0)).unwrap();
        render(&mut synth, 200);
        assert_eq!(synth.active_voices(), 2);
        synth.schedule(off(200, 1)).unwrap();
        render(&mut synth, 200);
        assert!(synth.pool().slot(0).unwrap().released);
        assert!(!synth.pool().slot(1).unwrap().released);
    }

    fn steady_saw(kernel: Kernel) -> Synth {
        let flat = AdsrConfig {
            curve: Curve::Linear,
            attack_seconds: 0.001,
            decay_seconds: 0.001,
            sustain: 1.0,
            release_seconds: 0.005,
        };
        let mut synth = Synth::new(
            SynthConfig {
                voices: 1,
                queue_capacity: 4,
                master_gain: 0.2,
                voice: VoiceConfig {
                    morph: 3.0,
                    ..VoiceConfig::plain(flat)
                },
                kernel,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap();
        synth.schedule(on(0, 1, 100.0)).unwrap();
        synth
    }

    fn render_until(synth: &mut Synth, done: impl Fn(&Synth) -> bool) -> (Vec<f32>, usize) {
        let mut samples = Vec::new();
        for blocks in 1..=2000 {
            samples.extend(render(synth, 128));
            if done(synth) {
                return (samples, blocks);
            }
        }
        panic!("the switch did not finish in 2,000 blocks");
    }

    fn largest_step(samples: &[f32]) -> f32 {
        samples
            .windows(2)
            .fold(0.0_f32, |step, pair| step.max((pair[1] - pair[0]).abs()))
    }

    #[test]
    fn the_synth_starts_with_the_kernel_it_is_given() {
        for kernel in [Kernel::Dirichlet, Kernel::Jackson] {
            let synth = steady_saw(kernel);
            assert_eq!(synth.kernel(), kernel);
            assert_eq!(synth.requested_kernel(), kernel);
            assert!(synth.kernels.tables().same_samples(&Wavetables::new(kernel)));
        }
    }

    #[test]
    fn the_crossfade_has_no_step_beyond_what_the_two_kernels_already_have() {
        let steady = |kernel| {
            let mut synth = steady_saw(kernel);
            render(&mut synth, 2_000);
            largest_step(&render(&mut synth, 4_000))
        };
        let allowed_by_waves = steady(Kernel::Dirichlet).max(steady(Kernel::Fejer));
        let mut synth = steady_saw(Kernel::Dirichlet);
        render(&mut synth, 2_000);
        synth.set_kernel(Kernel::Fejer);
        let (samples, _) = render_until(&mut synth, |synth| synth.kernel() == Kernel::Fejer);
        // Crossfade length is 5 ms at RATE (40 frames at 8 kHz).
        let fade = usize::try_from(seconds_to_frames(0.005, f64::from(RATE))).unwrap().max(1);
        let mut more = samples;
        more.extend(render(&mut synth, 1_000));
        let allowed = 1.1 * allowed_by_waves + 2.0 * 0.2 / narrow(index_to_f64(fade));
        let seen = largest_step(&more);
        assert!(seen <= allowed, "step {seen} against {allowed}");
    }

    #[test]
    fn a_switch_is_deterministic() {
        let run = || {
            let mut synth = steady_saw(Kernel::Dirichlet);
            render(&mut synth, 300);
            synth.set_kernel(Kernel::RaisedCosine);
            render_until(&mut synth, |synth| synth.kernel() == Kernel::RaisedCosine).0
        };
        let (first, second) = (run(), run());
        assert!(first.iter().zip(&second).all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    #[test]
    fn frames_and_seconds_convert() {
        let mut synth = small();
        render(&mut synth, 4000);
        assert_eq!(synth.frame_after(0.5), 8000);
        assert!((synth.seconds_at(8000) - 1.0).abs() < 1e-12);
    }
}
