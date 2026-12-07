//! Which wavetable a note reads, and the switch from one to another.
//!
//! A table holds the harmonics that fit under Nyquist for one frequency. A note whose pitch can
//! rise while it sounds (a detuned copy, a pitch route) needs the table for the highest frequency
//! it can reach. The voice checks once per segment: a table with fewer harmonics is taken at once,
//! a brighter one only when the note would still fit it with a margin, so a vibrato never switches
//! tables back and forth. The switch crossfades, reading both tables, as the kernel switch does.
//!
//! The tables are read with their loudness gains at the pitch the note sounds at, which the voice
//! gives every few samples (`wavetable/levels.rs`): the gain moves with the pitch, not with the table.

use crate::wavetable::{Level, Wavetables};

/// A table switch takes this many samples, as the weight of the new table rises.
const BLEND_SAMPLES: f32 = 64.0;

/// A table brighter than the one in use is taken only if the note would still fit it with its
/// frequency raised by this much.
const BRIGHTER_MARGIN: f32 = 1.2;

/// The table the oscillators read: its index and, while a switch runs, the table being left and
/// the weight of the new one.
pub(crate) type TableRead = (usize, Option<(usize, f32)>);

/// The table a note reads and, while it moves to another, the one it leaves; and where the note's
/// pitch falls among the tables' reference notes.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Band {
    index: usize,
    /// The table being left and the weight of the new one, while the switch runs.
    blend: Option<(usize, f32)>,
    level: Level,
}

impl Band {
    /// A note that starts on table `index`.
    pub(crate) fn at(index: usize) -> Self {
        Self {
            index,
            ..Self::default()
        }
    }

    /// Follows the pitch the note sounds at, `frequency_hz`, for the tables' gains.
    pub(crate) fn hear(&mut self, tables: &Wavetables, frequency_hz: f32) {
        self.level = tables.levels().level_at(frequency_hz);
    }

    /// Where the note's pitch falls among the tables' reference notes.
    pub(crate) const fn level(&self) -> Level {
        self.level
    }

    /// The table in use and the blend with the one it leaves, for the oscillators to read.
    pub(crate) const fn read(&self) -> TableRead {
        (self.index, self.blend)
    }

    /// Checks the table against `reach_hz`, the highest frequency the note can reach; a switch
    /// that is running is left to finish.
    pub(crate) fn follow(&mut self, tables: &Wavetables, reach_hz: f32, sample_rate: f32) {
        if self.blend.is_some() {
            return;
        }
        // A reach at or above Nyquist has no table that fits: the poorest one aliases least.
        let wanted = tables.table_index_for(reach_hz, sample_rate).unwrap_or(0);
        let brighter_fits = wanted > self.index
            && tables
                .table_index_for(reach_hz * BRIGHTER_MARGIN, sample_rate)
                .is_some_and(|margin| margin > self.index);
        if wanted < self.index || brighter_fits {
            self.blend = Some((self.index, 0.0));
            self.index = wanted;
        }
    }

    /// Moves a running switch one sample on.
    pub(crate) fn advance(&mut self) {
        self.blend = self
            .blend
            .map(|(from, weight)| (from, weight + 1.0 / BLEND_SAMPLES))
            .filter(|(_, weight)| *weight < 1.0);
    }

    /// The table in use.
    #[cfg(test)]
    pub(crate) const fn index(&self) -> usize {
        self.index
    }

    /// Whether a switch is running.
    #[cfg(test)]
    pub(crate) const fn is_switching(&self) -> bool {
        self.blend.is_some()
    }
}
