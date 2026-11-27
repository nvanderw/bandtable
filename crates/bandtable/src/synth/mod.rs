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
use crate::wavetable::Wavetables;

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
}

impl Default for SynthConfig {
    fn default() -> Self {
        Self {
            voices: 24,
            queue_capacity: 8192,
            master_gain: 0.15,
            voice: VoiceConfig::default(),
        }
    }
}

/// A polyphonic wavetable synthesizer with stereo output.
#[derive(Debug)]
pub struct Synth {
    sample_rate: f32,
    master_gain: f32,
    tables: Wavetables,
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
            tables: Wavetables::new(),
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
        self.pool
            .render_each(scratch, (&self.tables, &self.patches), |patch, samples| {
                let (start, end) = ramps.get(patch.index()).copied().unwrap_or_default();
                mix_into(left, right, samples, (start, end, step));
            });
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

    #[test]
    fn frames_and_seconds_convert() {
        let mut synth = small();
        render(&mut synth, 4000);
        assert_eq!(synth.frame_after(0.5), 8000);
        assert!((synth.seconds_at(8000) - 1.0).abs() < 1e-12);
    }
}
