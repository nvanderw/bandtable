//! The safe core of the C ABI: a synth plus its fixed render buffer, and the status codes.
//!
//! After [`Engine::new`] nothing allocates, so the WASM linear memory never grows. A growth would
//! detach the worklet's `Float32Array` view of the buffer (the loader re-creates the view if
//! `memory.buffer` has changed, but a steady state is better).

use mt_synth::{NoteKey, Synth, SynthConfig, SynthEvent, note_events};

/// The frames per `AudioWorklet` render quantum, fixed by the Web Audio specification.
pub const RENDER_QUANTUM: usize = 128;

/// The result of a call across the C ABI. The numbers are part of the ABI and never change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Status {
    /// The call succeeded.
    Ok = 0,
    /// The synth's event queue is full; nothing was scheduled.
    QueueFull = 1,
    /// The handle was null.
    NullHandle = 2,
    /// An argument was not finite, negative, or an end before its start.
    InvalidArgument = 3,
}

impl Status {
    /// The code that crosses the ABI.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Ok => 0,
            Self::QueueFull => 1,
            Self::NullHandle => 2,
            Self::InvalidArgument => 3,
        }
    }
}

/// A note to schedule, in seconds from the next sample to render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteRequest {
    /// The note's identity; unisons are distinct keys.
    pub key: u32,
    /// When it starts.
    pub start_seconds: f64,
    /// When it is released.
    pub end_seconds: f64,
    /// Its pitch in hertz.
    pub frequency_hz: f32,
    /// Its loudness, 0 to 1.
    pub velocity: f32,
}

/// A synth and the buffer it renders into.
#[derive(Debug)]
pub struct Engine {
    synth: Synth,
    queue_capacity: usize,
    buffer: [f32; RENDER_QUANTUM],
}

impl Engine {
    /// Builds the engine. The only allocation: tables, voices and the event queue.
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        let config = SynthConfig::default();
        Self {
            synth: Synth::new(config, sample_rate),
            queue_capacity: config.queue_capacity,
            buffer: [0.0; RENDER_QUANTUM],
        }
    }

    /// Schedules a note's on and off events, converting seconds to frames.
    ///
    /// Seconds count from the next sample to render, so the loader schedules a whole piece
    /// right after `clear` and it starts immediately.
    pub fn schedule(&mut self, request: NoteRequest) -> Status {
        let finite = request.start_seconds.is_finite()
            && request.end_seconds.is_finite()
            && request.frequency_hz.is_finite()
            && request.velocity.is_finite();
        if !finite || request.start_seconds < 0.0 || request.end_seconds < request.start_seconds {
            return Status::InvalidArgument;
        }
        let events = note_events(
            NoteKey(request.key),
            self.synth.frame_after(request.start_seconds),
            self.synth.frame_after(request.end_seconds),
            request.frequency_hz,
            request.velocity,
        );
        self.push_pair(events)
    }

    /// Both events or neither: a note-on without its note-off would sound forever.
    fn push_pair(&mut self, events: [SynthEvent; 2]) -> Status {
        let free = self.queue_capacity.saturating_sub(self.synth.queued());
        if free < events.len() {
            return Status::QueueFull;
        }
        for event in events {
            if self.synth.schedule(event).is_err() {
                return Status::QueueFull;
            }
        }
        Status::Ok
    }

    /// Stops every voice and drops every waiting event (the stop button).
    pub fn clear(&mut self) {
        self.synth.clear();
    }

    /// Renders `frames` samples into the internal buffer and returns them, or `None` if
    /// `frames` is more than [`RENDER_QUANTUM`].
    pub fn render(&mut self, frames: usize) -> Option<&[f32]> {
        let block = self.buffer.get_mut(..frames)?;
        self.synth.render(block);
        self.buffer.get(..frames)
    }

    /// The address of the render buffer, for the host to read the rendered samples from.
    #[must_use]
    pub const fn buffer_pointer(&self) -> *const f32 {
        self.buffer.as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(start: f64, end: f64) -> NoteRequest {
        NoteRequest {
            key: 1,
            start_seconds: start,
            end_seconds: end,
            frequency_hz: 440.0,
            velocity: 1.0,
        }
    }

    fn loudest(engine: &mut Engine, quanta: usize) -> f32 {
        let mut peak = 0.0_f32;
        for _ in 0..quanta {
            let block = engine.render(RENDER_QUANTUM).unwrap();
            peak = block
                .iter()
                .fold(peak, |peak, sample| peak.max(sample.abs()));
        }
        peak
    }

    #[test]
    fn status_codes_are_stable() {
        assert_eq!(Status::Ok.code(), 0);
        assert_eq!(Status::QueueFull.code(), 1);
        assert_eq!(Status::NullHandle.code(), 2);
        assert_eq!(Status::InvalidArgument.code(), 3);
    }

    #[test]
    fn seconds_become_frames_at_the_sample_rate() {
        let mut engine = Engine::new(8000.0);
        assert_eq!(engine.schedule(request(0.5, 1.0)), Status::Ok);
        // The note-on is at frame 4000 = 31.25 quanta: 31 quanta are silent.
        assert!(loudest(&mut engine, 31) < f32::EPSILON);
        assert!(loudest(&mut engine, 8) > 0.01);
    }

    #[test]
    fn invalid_arguments_are_rejected_and_schedule_nothing() {
        let mut engine = Engine::new(8000.0);
        assert_eq!(
            engine.schedule(request(f64::NAN, 1.0)),
            Status::InvalidArgument
        );
        assert_eq!(engine.schedule(request(-1.0, 1.0)), Status::InvalidArgument);
        assert_eq!(engine.schedule(request(2.0, 1.0)), Status::InvalidArgument);
        let mut infinite = request(0.0, 1.0);
        infinite.frequency_hz = f32::INFINITY;
        assert_eq!(engine.schedule(infinite), Status::InvalidArgument);
        assert_eq!(engine.synth.queued(), 0);
    }

    #[test]
    fn a_full_queue_reports_queue_full_and_never_splits_a_pair() {
        let mut engine = Engine::new(8000.0);
        let capacity = engine.queue_capacity;
        for _ in 0..capacity.div_euclid(2) {
            assert_eq!(engine.schedule(request(0.0, 1.0)), Status::Ok);
        }
        assert_eq!(engine.schedule(request(0.0, 1.0)), Status::QueueFull);
        assert_eq!(engine.synth.queued(), capacity);
    }

    #[test]
    fn render_refuses_more_than_one_quantum() {
        let mut engine = Engine::new(8000.0);
        assert!(engine.render(RENDER_QUANTUM + 1).is_none());
        assert_eq!(
            engine.render(RENDER_QUANTUM).map(<[f32]>::len),
            Some(RENDER_QUANTUM)
        );
        assert_eq!(engine.render(0).map(<[f32]>::len), Some(0));
    }

    #[test]
    fn clear_silences_everything() {
        let mut engine = Engine::new(8000.0);
        assert_eq!(engine.schedule(request(0.0, 10.0)), Status::Ok);
        engine.render(RENDER_QUANTUM);
        engine.clear();
        assert!(loudest(&mut engine, 1) < f32::EPSILON);
    }
}
