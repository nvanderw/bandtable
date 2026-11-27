//! The synth: wavetables, a voice pool and an event queue, tied together.
//!
//! **Real-time contract.** [`Synth::new`] does all the allocation: the tables, the voices and
//! the fixed-capacity event queue. [`Synth::schedule`] returns `Err(QueueFull)` rather than
//! growing the queue. [`Synth::render`] applies events at their exact sample offsets within the
//! block, mixes the voices, multiplies by the master gain and passes the mix through a look-ahead
//! limiter (so the output lags the events by about 2 ms). Neither allocates, locks, does I/O or
//! panics, and rendering is deterministic for a given event list, sample rate and configuration.

use crate::cast::{frames_to_f64, seconds_to_frames};
use crate::event_queue::{EventKind, EventQueue, NoteKey, QueueFull, SynthEvent};
use crate::limiter::Limiter;
use crate::voice::{NoteParams, VoiceConfig};
use crate::voice_pool::VoicePool;
use crate::wavetable::Wavetables;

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

/// A polyphonic wavetable synthesizer.
#[derive(Debug)]
pub struct Synth {
    sample_rate: f32,
    master_gain: f32,
    tables: Wavetables,
    pool: VoicePool,
    queue: EventQueue,
    limiter: Limiter,
    /// The frame at the start of the next block.
    frame: u64,
}

impl Synth {
    /// Builds a synth. This is the only place that allocates.
    #[must_use]
    pub fn new(config: SynthConfig, sample_rate: f32) -> Self {
        Self {
            sample_rate,
            master_gain: config.master_gain,
            tables: Wavetables::new(),
            pool: VoicePool::new(config.voices, config.voice, sample_rate),
            queue: EventQueue::with_capacity(config.queue_capacity),
            limiter: Limiter::new(sample_rate),
            frame: 0,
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
    }

    /// Fills `out` with the next samples (mono), applying events at their exact frames.
    pub fn render(&mut self, out: &mut [f32]) {
        let block_start = self.frame;
        let length = u64::try_from(out.len()).unwrap_or(u64::MAX);
        let block_end = block_start.saturating_add(length);
        let mut position = 0_usize;
        loop {
            let now = block_start.saturating_add(u64::try_from(position).unwrap_or(u64::MAX));
            while let Some(event) = self
                .queue
                .peek()
                .copied()
                .filter(|event| event.frame <= now)
            {
                self.queue.pop();
                self.apply(event.kind);
            }
            if position >= out.len() {
                break;
            }
            let segment_end_frame = self
                .queue
                .peek()
                .map_or(block_end, |event| event.frame.min(block_end));
            let segment_length =
                usize::try_from(segment_end_frame.saturating_sub(now)).unwrap_or(out.len());
            let end = position
                .saturating_add(segment_length.max(1))
                .min(out.len());
            if let Some(segment) = out.get_mut(position..end) {
                segment.fill(0.0);
                self.pool.render_add(segment, &self.tables);
                apply_master_gain(segment, self.master_gain, &mut self.limiter);
            }
            position = end;
        }
        self.frame = block_end;
    }

    fn apply(&mut self, kind: EventKind) {
        match kind {
            EventKind::NoteOn {
                key,
                frequency_hz,
                velocity,
            } => {
                if let Some(table_index) =
                    self.tables.table_index_for(frequency_hz, self.sample_rate)
                {
                    let params = NoteParams {
                        key,
                        table_index,
                        frequency_hz,
                        velocity: velocity.clamp(0.0, 1.0),
                    };
                    self.pool.note_on(params);
                }
            }
            EventKind::NoteOff { key } => {
                self.pool.note_off(key);
            }
            EventKind::AllOff => self.pool.all_off(),
        }
    }
}

/// The mix: the sum of the voices times the master gain, through the limiter.
fn apply_master_gain(samples: &mut [f32], gain: f32, limiter: &mut Limiter) {
    for sample in samples {
        *sample = limiter.process(*sample * gain);
    }
}

/// A convenience for hosts: a note-on and its note-off, as two events at frames.
#[must_use]
pub fn note_events(
    key: NoteKey,
    start: u64,
    end: u64,
    frequency_hz: f32,
    velocity: f32,
) -> [SynthEvent; 2] {
    [
        SynthEvent {
            frame: start,
            kind: EventKind::NoteOn {
                key,
                frequency_hz,
                velocity,
            },
        },
        SynthEvent {
            frame: end.max(start),
            kind: EventKind::NoteOff { key },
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

    fn on(frame: u64, key: u32, frequency_hz: f32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOn {
                key: NoteKey(key),
                frequency_hz,
                velocity: 1.0,
            },
        }
    }

    fn off(frame: u64, key: u32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOff { key: NoteKey(key) },
        }
    }

    fn render(synth: &mut Synth, count: usize) -> Vec<f32> {
        let mut out = vec![0.0; count];
        synth.render(&mut out);
        out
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
        for event in note_events(NoteKey(1), 0, 800, 440.0, 1.0) {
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
