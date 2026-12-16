//! The fixed-capacity queue of scheduled events, sorted by frame.

use alloc::vec::Vec;
use core::fmt;

use crate::patch::PatchId;

/// A caller-chosen identity of a note.
///
/// Voices are keyed by this, not by pitch, so two voices on one pitch (a unison between chorale
/// voices) are two notes. (The TS pool keyed by MIDI number, which merged them.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NoteKey(pub u32);

/// What happens at an event's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    /// Start a note. A frequency at or above Nyquist, or not positive, is silent.
    NoteOn {
        /// The note's identity.
        key: NoteKey,
        /// Its pitch in hertz.
        frequency_hz: f32,
        /// Its loudness, 0 to 1.
        velocity: f32,
        /// The patch it plays with.
        patch: PatchId,
    },
    /// Release the oldest sounding note with this key.
    NoteOff {
        /// The note's identity.
        key: NoteKey,
    },
    /// Release every note.
    AllOff,
    /// The tempo changes: the seconds one quarter note lasts from this frame on. The delay's note
    /// values follow it. Before the first such event the tempo is 120 quarters a minute.
    Tempo {
        /// How long a quarter note lasts, in seconds.
        seconds_per_quarter: f32,
    },
}

/// An event at an exact sample frame, counted from the start of the synth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SynthEvent {
    /// The frame (sample index) at which the event takes effect.
    pub frame: u64,
    /// What happens.
    pub kind: EventKind,
}

/// The queue is full: it never grows (that would allocate in the audio path).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueFull;

impl fmt::Display for QueueFull {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("the synth's event queue is full")
    }
}

impl core::error::Error for QueueFull {}

/// Events sorted by frame, in insertion order among equal frames. Allocated once.
#[derive(Debug)]
pub struct EventQueue {
    events: Vec<SynthEvent>,
    head: usize,
    capacity: usize,
}

impl EventQueue {
    /// A queue that holds up to `capacity` events. This allocates.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            events: Vec::with_capacity(capacity),
            head: 0,
            capacity,
        }
    }

    /// The maximum number of waiting events the queue holds.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// The number of events waiting.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.events.len().saturating_sub(self.head)
    }

    /// `true` if nothing is waiting.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Atomically pushes both events (e.g., a note-on and its note-off) or neither.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] if fewer than two slots are free; the queue is left unchanged.
    pub fn push_pair(&mut self, events: [SynthEvent; 2]) -> Result<(), QueueFull> {
        if self.capacity.saturating_sub(self.len()) < events.len() {
            return Err(QueueFull);
        }
        for event in events {
            self.push(event)?;
        }
        Ok(())
    }

    /// Adds an event, keeping the order. Never allocates.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] when `capacity` events are already waiting.
    pub fn push(&mut self, event: SynthEvent) -> Result<(), QueueFull> {
        if self.len() >= self.capacity {
            return Err(QueueFull);
        }
        if self.events.len() >= self.capacity {
            // Full of already-popped events at the front: slide the live ones down.
            self.events.drain(..self.head);
            self.head = 0;
        }
        let waiting = self.events.get(self.head..).unwrap_or(&[]);
        let position = self
            .head
            .saturating_add(waiting.partition_point(|queued| queued.frame <= event.frame));
        self.events.insert(position, event);
        Ok(())
    }

    /// The next event, without removing it.
    #[must_use]
    pub fn peek(&self) -> Option<&SynthEvent> {
        self.events.get(self.head)
    }

    /// Removes and returns the next event.
    pub fn pop(&mut self) -> Option<SynthEvent> {
        let event = self.events.get(self.head).copied()?;
        self.head = self.head.saturating_add(1);
        if self.head >= self.events.len() {
            self.events.clear();
            self.head = 0;
        }
        Some(event)
    }

    /// Drops every waiting event.
    pub fn clear(&mut self) {
        self.events.clear();
        self.head = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn off(frame: u64, key: u32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOff { key: NoteKey(key) },
        }
    }

    fn drained(queue: &mut EventQueue) -> Vec<(u64, u32)> {
        let mut out = Vec::new();
        while let Some(event) = queue.pop() {
            if let EventKind::NoteOff { key } = event.kind {
                out.push((event.frame, key.0));
            }
        }
        out
    }

    #[test]
    fn events_come_out_sorted_by_frame_and_in_insertion_order_for_equal_frames() {
        let mut queue = EventQueue::with_capacity(8);
        for (frame, key) in [(30, 1), (10, 2), (20, 3), (10, 4), (30, 5)] {
            queue.push(off(frame, key)).unwrap();
        }
        assert_eq!(drained(&mut queue), vec![(10, 2), (10, 4), (20, 3), (30, 1), (30, 5)]);
        assert!(queue.is_empty());
    }

    #[test]
    fn a_full_queue_refuses_and_never_grows() {
        let mut queue = EventQueue::with_capacity(2);
        queue.push(off(1, 1)).unwrap();
        queue.push(off(2, 2)).unwrap();
        assert_eq!(queue.push(off(3, 3)), Err(QueueFull));
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.events.capacity(), 2);
    }

    #[test]
    fn popped_slots_are_reused_without_growing() {
        let mut queue = EventQueue::with_capacity(3);
        for round in 0..20_u64 {
            queue.push(off(round * 2, 1)).unwrap();
            queue.push(off(round * 2 + 1, 2)).unwrap();
            assert_eq!(queue.pop().map(|e| e.frame), Some(round * 2));
            assert_eq!(queue.pop().map(|e| e.frame), Some(round * 2 + 1));
        }
        queue.push(off(1, 1)).unwrap();
        queue.push(off(2, 2)).unwrap();
        queue.pop();
        queue.push(off(3, 3)).unwrap();
        queue.push(off(4, 4)).unwrap();
        assert_eq!(queue.events.capacity(), 3);
        assert_eq!(drained(&mut queue), vec![(2, 2), (3, 3), (4, 4)]);
    }

    #[test]
    fn push_pair_is_atomic_when_only_one_slot_remains() {
        let mut queue = EventQueue::with_capacity(3);
        assert_eq!(queue.push_pair([off(1, 1), off(2, 2)]), Ok(()));
        assert_eq!(queue.len(), 2);
        // Only 1 slot remains free: push_pair must reject without leaking either event.
        assert_eq!(queue.push_pair([off(3, 3), off(4, 4)]), Err(QueueFull));
        assert_eq!(queue.len(), 2);
        assert_eq!(drained(&mut queue), vec![(1, 1), (2, 2)]);
    }

    #[test]
    fn the_queue_always_pops_in_sorted_order() {
        bandtable_proptest::check!(
            "synth_event_queue_sorted",
            |source| source.vec_of(0, 40, |s| s.i64_in(0, 50)),
            |frames| {
                let mut queue = EventQueue::with_capacity(64);
                for (key, frame) in frames.iter().enumerate() {
                    let _ = queue.push(off(u64::try_from(*frame).unwrap_or(0), u32::try_from(key).unwrap_or(0)));
                }
                let popped = drained(&mut queue);
                popped.windows(2).all(|pair| pair[0].0 <= pair[1].0) && popped.len() == frames.len()
            }
        );
    }
}
