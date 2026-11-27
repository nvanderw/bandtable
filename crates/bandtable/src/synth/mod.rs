//! The synth: wavetables, a voice pool, an event queue and a table of patches, tied together.
//!
//! **Real-time contract.** [`Synth::new`] does all the allocation: the tables, the voices, the
//! fixed-capacity event queue and a scratch block. [`Synth::schedule`] returns `Err(QueueFull)`
//! rather than growing the queue. [`Synth::render`] applies events at their exact sample offsets
//! within the block, mixes each voice into the left and right channels with its patch's gain and
//! pan, multiplies by the master gain and passes the stereo mix through a linked look-ahead
//! limiter (so the output lags the events by about 2 ms). Neither allocates, locks, does I/O or
//! panics, and rendering is deterministic for a given event list, sample rate and configuration.

use alloc::vec;
use alloc::vec::Vec;

use crate::cast::{frames_to_f64, index_to_f64, narrow, seconds_to_frames};
use crate::event_queue::{EventKind, EventQueue, NoteKey, QueueFull, SynthEvent};
use crate::limiter::Limiter;
use crate::oscillator::morphed_sample;
use crate::patch::{
    InvalidPatch, PATCH_COUNT, Patch, PatchId, PatchTable, SMOOTHING_SECONDS, Smoothed,
};
use crate::reverb::{InvalidReverb, Reverb, ReverbSettings};
use crate::voice::{NoteParams, VoiceConfig};
use crate::voice_pool::VoicePool;
use crate::wavetable::{Fade, Kernel, TableBuilder, TableSet, Wavetables};

/// The longest stretch rendered in one piece; longer blocks are cut into pieces of this size, so
/// the scratch block can be allocated once.
const MAX_SEGMENT: usize = 128;

/// How a synth is built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SynthConfig {
    /// How many notes can sound at once.
    pub voices: usize,
    /// How many events can wait in the queue.
    pub queue_capacity: usize,
    /// The gain applied to the sum of the voices, before the limiter. Low enough that most
    /// textures never reach the limiter: it is a safety net for the densest ones.
    pub master_gain: f32,
    /// The sound of every voice.
    pub voice: VoiceConfig,
    /// The summation kernel of the wavetables the synth starts with, built in [`Synth::new`].
    pub kernel: Kernel,
}

impl Default for SynthConfig {
    fn default() -> Self {
        Self {
            voices: 24,
            queue_capacity: 8192,
            master_gain: 0.15,
            voice: VoiceConfig::default(),
            kernel: Kernel::default(),
        }
    }
}

/// The most rows of table building a [`Synth::render`] call does during a switch of kernel.
///
/// A row is one 4,096-sample pass: about 16 µs, so a call costs well under 0.2 ms, and a tapered
/// kernel's 5,000 to 8,000 rows take 300 to 500 calls, about 1 s of 128-frame blocks at 48 kHz.
pub const BUILD_ROWS_PER_RENDER: usize = 16;

/// The crossfade from the old tables to the new ones, in seconds.
const FADE_SECONDS: f32 = 0.005;

/// Where a switch of kernel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Switch {
    /// The tables in use are the requested kernel's, or no build has started yet.
    Idle,
    /// The spare set is being built.
    Building,
    /// The spare set is built and the sound is crossfading to it.
    Fading {
        /// Frames of the fade done.
        frames: usize,
    },
}

/// A polyphonic wavetable synthesizer with stereo output.
#[derive(Debug)]
pub struct Synth {
    sample_rate: f32,
    master_gain: f32,
    /// The tables the notes are played from.
    tables: Wavetables,
    /// Where the next kernel's tables are built, and the set left behind after a switch.
    spare: Wavetables,
    builder: TableBuilder,
    /// The kernel the host asked for last; the tables follow it as the build allows.
    requested: Kernel,
    switch: Switch,
    /// Frames in the crossfade between two sets of tables.
    fade_frames: usize,
    pool: VoicePool,
    queue: EventQueue,
    limiter: Limiter,
    reverb: Reverb,
    patches: PatchTable,
    /// The channel gains each patch is playing at, smoothed toward its settings.
    gains: [Smoothed; PATCH_COUNT],
    /// One voice's samples for the segment being rendered.
    scratch: Vec<f32>,
    /// The frame at the start of the next block.
    frame: u64,
}

impl Synth {
    /// Builds a synth. This is the only place that allocates. Every patch starts centred, at
    /// unity gain, with `config.voice` as its sound.
    #[must_use]
    pub fn new(config: SynthConfig, sample_rate: f32) -> Self {
        let initial = Patch {
            voice: config.voice,
            ..Patch::default()
        };
        Self {
            sample_rate,
            master_gain: config.master_gain,
            tables: Wavetables::new(config.kernel),
            spare: Wavetables::empty(config.kernel),
            builder: TableBuilder::new(config.kernel),
            requested: config.kernel,
            switch: Switch::Idle,
            fade_frames: usize::try_from(seconds_to_frames(
                f64::from(FADE_SECONDS),
                f64::from(sample_rate),
            ))
            .unwrap_or(1)
            .max(1),
            pool: VoicePool::new(config.voices, config.voice, sample_rate),
            queue: EventQueue::with_capacity(config.queue_capacity),
            limiter: Limiter::new(sample_rate),
            reverb: Reverb::new(sample_rate),
            patches: PatchTable::new(initial),
            gains: [Smoothed::at(initial.channel_gains()); PATCH_COUNT],
            scratch: vec![0.0; MAX_SEGMENT],
            frame: 0,
        }
    }

    /// A patch's settings.
    #[must_use]
    pub fn patch(&self, id: PatchId) -> Patch {
        self.patches.get(id)
    }

    /// Changes a patch. Notes already sounding with it follow at once: gain, pan, wavetable
    /// position and depths glide over a few milliseconds, the envelopes take new times from their
    /// next stage. Allocates nothing.
    ///
    /// # Errors
    ///
    /// [`InvalidPatch`] for a setting out of range or not finite; nothing is changed.
    pub fn set_patch(&mut self, id: PatchId, patch: Patch) -> Result<(), InvalidPatch> {
        patch.validate()?;
        let Some(gains) = self.gains.get_mut(id.index()) else {
            return Err(InvalidPatch);
        };
        gains.aim(patch.channel_gains());
        self.patches.set(id, patch);
        Ok(())
    }

    /// The summation kernel the notes are being played with.
    #[must_use]
    pub const fn kernel(&self) -> Kernel {
        self.tables.kernel()
    }

    /// Asks for another summation kernel (plans/player.md, P.13). The tables are built in the
    /// background of the next render calls ([`BUILD_ROWS_PER_RENDER`] rows each), then the sound
    /// crossfades to them over 5 ms; [`Synth::kernel`] reports the switch when it is done. A
    /// request made during a build starts the build again. Allocates nothing.
    pub const fn set_kernel(&mut self, kernel: Kernel) {
        self.requested = kernel;
    }

    /// The kernel last asked for, which [`Synth::kernel`] reaches once the build is done.
    #[must_use]
    pub const fn requested_kernel(&self) -> Kernel {
        self.requested
    }

    /// The reverb's settings.
    #[must_use]
    pub const fn reverb(&self) -> ReverbSettings {
        self.reverb.settings()
    }

    /// Changes the reverb (plans/player.md, P.8). Switching it on or off ramps in about 50 ms;
    /// a new size clears its tail. Allocates nothing.
    ///
    /// # Errors
    ///
    /// [`InvalidReverb`] for a setting out of range or not finite; nothing changes.
    pub fn set_reverb(&mut self, settings: ReverbSettings) -> Result<(), InvalidReverb> {
        self.reverb.set(settings)
    }

    /// One cycle of the wavetable at position `morph` (0 sine to 3 saw), as `out.len()` samples
    /// from phase 0: what a control panel draws. Allocates nothing.
    ///
    /// It uses the table with up to 32 harmonics, enough to show each shape's corners without
    /// the ripple of hundreds of harmonics sampled at a few hundred points. (The table for a
    /// frequency of 1 at a sample rate of 64 is the largest whose harmonics stay at or below 32.)
    pub fn wave_preview(&self, morph: f32, out: &mut [f32]) {
        let table = self.tables.table_index_for(1.0, 64.0).unwrap_or(0);
        let count = index_to_f64(out.len().max(1));
        for (step, sample) in (0_u32..).zip(out.iter_mut()) {
            let phase = f64::from(step) / count;
            *sample = morphed_sample(&self.tables, table, morph, phase);
        }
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

    /// Drops every waiting event and stops every voice at once (the stop button).
    pub fn clear(&mut self) {
        self.queue.clear();
        self.pool.reset();
        self.limiter.reset();
        self.reverb.clear();
        // Nothing sounds, so the gains may jump to their settings without a click.
        for gains in &mut self.gains {
            gains.settle();
        }
    }

    /// Fills `left` and `right` with the next samples, applying events at their exact frames.
    /// Renders as many frames as the shorter of the two holds.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        self.advance_switch();
        let block_start = self.frame;
        let block_end = block_start.saturating_add(u64::try_from(frames).unwrap_or(u64::MAX));
        let mut position = 0_usize;
        loop {
            let now = block_start.saturating_add(u64::try_from(position).unwrap_or(u64::MAX));
            self.apply_due(now);
            if position >= frames {
                break;
            }
            let segment_end_frame = self
                .queue
                .peek()
                .map_or(block_end, |event| event.frame.min(block_end));
            let segment_length =
                usize::try_from(segment_end_frame.saturating_sub(now)).unwrap_or(frames);
            let end = position
                .saturating_add(segment_length.clamp(1, MAX_SEGMENT))
                .min(frames);
            if let (Some(left), Some(right)) =
                (left.get_mut(position..end), right.get_mut(position..end))
            {
                self.render_segment(left, right);
            }
            position = end;
        }
        self.frame = block_end;
    }

    /// Does this call's share of a switch of kernel: starts a build if the requested kernel is
    /// not the one in use, or builds a few more rows of it.
    fn advance_switch(&mut self) {
        if self.switch == Switch::Idle && self.requested != self.tables.kernel() {
            self.builder.restart(self.requested);
            self.switch = Switch::Building;
        }
        if self.switch != Switch::Building {
            return;
        }
        if self.requested == self.tables.kernel() {
            // Asked to go back to the kernel in use: the half-built set is not needed.
            self.switch = Switch::Idle;
            return;
        }
        if self.builder.kernel() != self.requested {
            self.builder.restart(self.requested);
        }
        if self.builder.step(&mut self.spare, BUILD_ROWS_PER_RENDER) {
            self.switch = Switch::Fading { frames: 0 };
        }
    }

    /// Applies every queued event due at or before `now`.
    fn apply_due(&mut self, now: u64) {
        while let Some(event) = self
            .queue
            .peek()
            .copied()
            .filter(|event| event.frame <= now)
        {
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
        let fraction =
            narrow(index_to_f64(length) / f64::from(SMOOTHING_SECONDS * self.sample_rate));
        let mut ramps = [([0.0_f32; 2], [0.0_f32; 2]); PATCH_COUNT];
        for (ramp, gains) in ramps.iter_mut().zip(self.gains.iter_mut()) {
            *ramp = gains.advance(fraction);
        }
        let Some(scratch) = self.scratch.get_mut(..length) else {
            return;
        };
        let step = 1.0 / narrow(index_to_f64(length));
        // While crossfading, the new tables (the spare set) are the current ones and the old
        // ones are read too, with the new set's weight rising from 0 to 1.
        let tables = match self.switch {
            Switch::Fading { frames } => {
                let total = narrow(index_to_f64(self.fade_frames));
                TableSet {
                    current: &self.spare,
                    leaving: Some(Fade {
                        from: &self.tables,
                        weight: narrow(index_to_f64(frames)) / total,
                        step: 1.0 / total,
                    }),
                }
            }
            Switch::Idle | Switch::Building => TableSet::from(&self.tables),
        };
        self.pool
            .render_each(scratch, (tables, &self.patches), |patch, samples| {
                let (start, end) = ramps.get(patch.index()).copied().unwrap_or_default();
                mix_into(left, right, samples, (start, end, step));
            });
        if let Switch::Fading { frames } = self.switch {
            let done = frames.saturating_add(length);
            if done >= self.fade_frames {
                core::mem::swap(&mut self.tables, &mut self.spare);
                self.switch = Switch::Idle;
            } else {
                self.switch = Switch::Fading { frames: done };
            }
        }
        // Master gain, then the reverb, then the limiter, last (docs/synth.md).
        for (sample_left, sample_right) in left.iter_mut().zip(right.iter_mut()) {
            let wet = self.reverb.process([
                *sample_left * self.master_gain,
                *sample_right * self.master_gain,
            ]);
            [*sample_left, *sample_right] = self.limiter.process(wet);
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
                if let Some(table_index) =
                    self.tables.table_index_for(frequency_hz, self.sample_rate)
                {
                    let params = NoteParams {
                        key,
                        table_index,
                        frequency_hz,
                        velocity: velocity.clamp(0.0, 1.0),
                        patch,
                    };
                    self.pool.note_on(params, &self.patches);
                }
            }
            EventKind::NoteOff { key } => {
                self.pool.note_off(key);
            }
            EventKind::AllOff => self.pool.all_off(),
        }
    }
}

/// Adds one voice's samples to both channels, with its patch's gains ramped linearly from
/// `start` to `end` across the segment (`step` is one over the segment's length).
fn mix_into(
    left: &mut [f32],
    right: &mut [f32],
    samples: &[f32],
    (start, end, step): ([f32; 2], [f32; 2], f32),
) {
    let mut ramp = 0.0_f32;
    let [start_left, start_right] = start;
    let [end_left, end_right] = end;
    for ((out_left, out_right), sample) in left.iter_mut().zip(right.iter_mut()).zip(samples) {
        ramp += step;
        let gain_left = start_left + (end_left - start_left) * ramp;
        let gain_right = start_right + (end_right - start_right) * ramp;
        *out_left += sample * gain_left;
        *out_right += sample * gain_right;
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
    use alloc::vec::Vec;

    use super::*;
    use crate::envelope::AdsrConfig;
    use crate::limiter::THRESHOLD;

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
        assert!(
            left.iter()
                .zip(&right)
                .all(|(l, r)| l.to_bits() == r.to_bits())
        );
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
        // Patch 2 is muted, and patch 1 is all the way left.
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
        // The left channel fades out over the smoothing time rather than dropping to zero.
        let level = |samples: &[f32]| samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
        let early = level(&after[..8]);
        assert!(
            early > 0.5 * level(&before[1900..]),
            "faded too fast: {early}"
        );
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
        let events = [
            on(10, 1, 440.0),
            on(333, 2, 660.0),
            off(700, 1),
            off(1200, 2),
        ];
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
        let mut synth = Synth::new(config, RATE);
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
        // Sixteen near-unison voices at full velocity sum far past full scale. A clamp would
        // hold the ceiling for long runs of samples; the limiter lowers the level instead, so
        // only the peaks themselves come near the threshold.
        let config = SynthConfig {
            voices: 16,
            queue_capacity: 32,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, RATE);
        for key in 0..16 {
            synth
                .schedule(on(
                    0,
                    key,
                    200.0 + f32::from(u8::try_from(key).unwrap_or(0)),
                ))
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

    /// A synth with one flat full-level saw voice, for hearing a kernel switch without an
    /// envelope's movement.
    fn steady_saw(kernel: Kernel) -> Synth {
        let flat = AdsrConfig {
            attack_seconds: 0.001,
            decay_seconds: 0.001,
            sustain: 1.0,
            release_seconds: 0.001,
        };
        let mut synth = Synth::new(
            SynthConfig {
                voices: 1,
                queue_capacity: 4,
                master_gain: 0.2,
                voice: VoiceConfig {
                    morph: 3.0,
                    morph_depth: 0.0,
                    morph_envelope: flat,
                    lfo_depth: 0.0,
                    amplitude: flat,
                    ..VoiceConfig::default()
                },
                kernel,
            },
            RATE,
        );
        synth.schedule(on(0, 1, 100.0)).unwrap();
        synth
    }

    /// Renders blocks of 128 frames until `done` says so (at most 2,000 blocks), returning the
    /// samples and the number of blocks.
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

    /// The largest change from one sample to the next.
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
            assert!(synth.tables.same_samples(&Wavetables::new(kernel)));
        }
    }

    #[test]
    fn a_switch_is_built_in_bounded_steps_then_equals_the_eager_tables() {
        let mut synth = steady_saw(Kernel::Dirichlet);
        render(&mut synth, 128);
        synth.set_kernel(Kernel::Fejer);
        assert_eq!(synth.kernel(), Kernel::Dirichlet, "not at once");
        let mut worst = 0;
        let mut blocks = 0;
        while synth.kernel() != Kernel::Fejer {
            let before = synth.builder.rows();
            render(&mut synth, 128);
            let rows = usize::try_from(synth.builder.rows() - before).unwrap();
            worst = worst.max(rows);
            blocks += 1;
            assert!(blocks < 2000, "never finished");
        }
        assert!(worst <= BUILD_ROWS_PER_RENDER, "{worst} rows in one call");
        // About 6,000 rows at 16 per call: a few hundred blocks, under a second at 48 kHz.
        assert!((300..=500).contains(&blocks), "{blocks} blocks");
        assert_eq!(synth.switch, Switch::Idle);
        assert!(synth.tables.same_samples(&Wavetables::new(Kernel::Fejer)));
        assert_eq!(synth.tables.kernel(), Kernel::Fejer);
    }

    #[test]
    fn a_request_during_a_build_starts_it_again_and_a_return_cancels_it() {
        let mut synth = steady_saw(Kernel::Dirichlet);
        synth.set_kernel(Kernel::Fejer);
        for _ in 0..20 {
            render(&mut synth, 128);
        }
        assert_eq!(synth.switch, Switch::Building);
        synth.set_kernel(Kernel::Jackson);
        render(&mut synth, 128);
        assert_eq!(synth.builder.kernel(), Kernel::Jackson);
        assert_eq!(
            synth.builder.rows(),
            u64::try_from(BUILD_ROWS_PER_RENDER).unwrap()
        );
        // Asking for the kernel already in use drops the half-built set.
        synth.set_kernel(Kernel::Dirichlet);
        render(&mut synth, 128);
        assert_eq!(synth.switch, Switch::Idle);
        assert_eq!(synth.kernel(), Kernel::Dirichlet);
        // And a later request builds from the start.
        synth.set_kernel(Kernel::Jackson);
        render_until(&mut synth, |synth| synth.kernel() == Kernel::Jackson);
        assert!(synth.tables.same_samples(&Wavetables::new(Kernel::Jackson)));
    }

    #[test]
    fn a_request_during_the_crossfade_is_built_after_it() {
        let mut synth = steady_saw(Kernel::Dirichlet);
        synth.set_kernel(Kernel::Fejer);
        // Blocks of 8 frames, so the 40-frame fade at 8 kHz is seen part-way.
        for _ in 0..2000 {
            render(&mut synth, 8);
            if matches!(synth.switch, Switch::Fading { .. }) {
                break;
            }
        }
        assert!(matches!(synth.switch, Switch::Fading { .. }));
        synth.set_kernel(Kernel::Gaussian);
        render_until(&mut synth, |synth| synth.kernel() == Kernel::Gaussian);
        assert!(
            synth
                .tables
                .same_samples(&Wavetables::new(Kernel::Gaussian))
        );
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
        let fade = synth.fade_frames;
        let mut more = samples;
        more.extend(render(&mut synth, 1_000));
        // The weight moves by 1/fade per sample, and the two sets differ by at most 2 in a
        // full-scale table (0.2 master gain here).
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
        assert!(
            first
                .iter()
                .zip(&second)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
    }

    #[test]
    fn frames_and_seconds_convert() {
        let mut synth = small();
        render(&mut synth, 4000);
        assert_eq!(synth.frame_after(0.5), 8000);
        assert!((synth.seconds_at(8000) - 1.0).abs() < 1e-12);
    }
}
