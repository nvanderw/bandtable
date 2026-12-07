//! The tables' loudness gains (plans/synth-polish.md, P.3), kept beside the tables rather than in
//! their samples, and read at a note's pitch.
//!
//! Each table has the gain that gives it the sine's loudness at its reference note (`leveling.rs`).
//! A note takes its shape's gain at its own pitch, interpolated in log frequency between the reference
//! notes on either side, so its level moves smoothly as the pitch glides. A gain built into the
//! samples would step at every switch of table instead, by up to about 1.5 dB a table in the bass.
//!
//! The table a note reads is not always one of the two its gain comes from: it is chosen for the
//! highest frequency the note can reach, and at the synth's own rate, so above 48 kHz it holds harmonics
//! past hearing that the gain's tables do not. The gain is the right one for what is heard, but could
//! take that table past a peak of 1, so each table also keeps its *ceiling*, one over its peak, and a
//! read takes the smaller of the two.

use alloc::vec::Vec;

use libm::{log2, log2f};

use super::families::WaveFamily;
use super::leveling::reference_notes_hz;
use super::tables::{TABLE_COUNT, harmonic_ladder};
use crate::cast::narrow;

/// The last table that can be the lower of a pair.
const LAST_LOWER: usize = TABLE_COUNT - 2;

/// Where a pitch falls among the reference notes: the gain is table `lower`'s moved toward table
/// `lower + 1`'s by `weight`. Made only by [`Levels::level_at`], so `lower + 1` is a table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Level {
    lower: usize,
    weight: f32,
}

/// One frame's tables: the gain and the ceiling of each.
#[derive(Clone, Copy, Debug)]
struct Row {
    gains: [f32; TABLE_COUNT],
    ceilings: [f32; TABLE_COUNT],
}

impl Row {
    /// Tables not built yet: silent, with a gain of 1 and no ceiling.
    const UNBUILT: Self = Self {
        gains: [1.0; TABLE_COUNT],
        ceilings: [f32::INFINITY; TABLE_COUNT],
    };
}

/// The gain and ceiling of every table: a row for each frame of each family, a classic shape being a
/// frame of the classic family.
#[derive(Debug)]
pub(crate) struct Levels {
    /// `log2` of each table's reference note in hertz, falling strictly with the index.
    references: [f32; TABLE_COUNT],
    classic: [Row; 4],
    /// The frames of the families built on demand; empty until the family is first asked for.
    families: [Vec<Row>; 3],
}

impl Levels {
    /// Every table unbuilt, and no rows for the families built on demand.
    pub(super) fn new() -> Self {
        Self {
            references: reference_notes_hz(&harmonic_ladder()).map(|note| narrow(log2(note))),
            classic: [Row::UNBUILT; 4],
            families: [Vec::new(), Vec::new(), Vec::new()],
        }
    }

    /// Gives an on-demand family its rows, if it has none. **This allocates**: only on the control
    /// plane, with the family's tables (`Wavetables::allocate`).
    pub(super) fn allocate(&mut self, family: WaveFamily) {
        if let Some(rows) = family.extra_index().and_then(|index| self.families.get_mut(index))
            && rows.is_empty()
        {
            rows.resize(family.frames(), Row::UNBUILT);
        }
    }

    /// Sets the gain of table `index` of frame `frame` of `family`, and its ceiling, one over `peak`
    /// (no ceiling for a silent table).
    pub(super) fn set(&mut self, (family, frame): (WaveFamily, usize), index: usize, (gain, peak): (f32, f32)) {
        let row = family.extra_index().map_or_else(
            || self.classic.get_mut(frame),
            |extra| self.families.get_mut(extra).and_then(|rows| rows.get_mut(frame)),
        );
        let Some(row) = row else {
            return;
        };
        if let (Some(slot), Some(ceiling)) = (row.gains.get_mut(index), row.ceilings.get_mut(index)) {
            *slot = gain;
            *ceiling = 1.0 / peak;
        }
    }

    fn row(&self, family: WaveFamily, frame: usize) -> Option<&Row> {
        family.extra_index().map_or_else(
            || self.classic.get(frame),
            |extra| self.families.get(extra).and_then(|rows| rows.get(frame)),
        )
    }

    /// Where `frequency_hz` falls among the reference notes: above the first, at the first table's
    /// gain; below the last, at the last table's.
    pub(crate) fn level_at(&self, frequency_hz: f32) -> Level {
        let pitch = log2f(frequency_hz);
        let below = self.references.partition_point(|reference| *reference > pitch);
        let Some(lower) = below.checked_sub(1) else {
            return Level { lower: 0, weight: 0.0 };
        };
        let (Some(from), Some(to)) = (self.references.get(lower), self.references.get(below)) else {
            return Level {
                lower: LAST_LOWER,
                weight: 1.0,
            };
        };
        Level {
            lower,
            weight: (from - pitch) / (from - to),
        }
    }

    /// The gain table `read` of frame `frame` of `family` is read with at `level`, below its ceiling:
    /// 0 for a frame or table the family does not have, which reads as silence too.
    pub(crate) fn gain(&self, (family, frame): (WaveFamily, usize), level: Level, read: usize) -> f32 {
        let Some(row) = self.row(family, frame) else {
            return 0.0;
        };
        let (Some([low, high]), Some(ceiling)) = (
            row.gains.get(level.lower..).and_then(<[f32]>::first_chunk),
            row.ceilings.get(read),
        ) else {
            return 0.0;
        };
        (low + (high - low) * level.weight).min(*ceiling)
    }

    /// Every gain and ceiling of the classic shapes, in order.
    #[cfg(test)]
    fn classic_values(&self) -> impl Iterator<Item = f32> + '_ {
        self.classic
            .iter()
            .flat_map(|row| row.gains.iter().chain(&row.ceilings))
            .copied()
    }

    /// Whether every gain and ceiling of the classic shapes here is the same in `other`, bit for bit.
    #[cfg(test)]
    pub(crate) fn same_classic(&self, other: &Self) -> bool {
        self.classic_values()
            .zip(other.classic_values())
            .all(|(left, right)| left.to_bits() == right.to_bits())
    }

    /// The largest difference between a gain or ceiling of the classic shapes here and the same in
    /// `other`, relative to the larger.
    #[cfg(test)]
    pub(crate) fn largest_difference(&self, other: &Self) -> f32 {
        self.classic_values()
            .zip(other.classic_values())
            .map(|(left, right)| (left - right).abs() / left.abs().max(right.abs()).max(1.0))
            .fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The saw's tables at gains 0.5 and 0.25 in turn, each peaking at 1 but table 9, at 2.5.
    fn levels() -> Levels {
        let mut levels = Levels::new();
        for (index, gain) in (0..TABLE_COUNT).zip([0.5_f32, 0.25].into_iter().cycle()) {
            let peak = if index == 9 { 2.5 } else { 1.0 };
            levels.set((WaveFamily::Classic, 3), index, (gain, peak));
        }
        levels
    }

    /// The saw's gain at `hz`, read from table `read`.
    fn saw(levels: &Levels, hz: f32, read: usize) -> f32 {
        levels.gain((WaveFamily::Classic, 3), levels.level_at(hz), read)
    }

    #[test]
    fn at_a_reference_note_a_table_has_its_own_gain_and_between_two_a_blend() {
        let levels = levels();
        let notes = reference_notes_hz(&harmonic_ladder());
        for (index, note) in notes.iter().enumerate().skip(1) {
            let gain = saw(&levels, narrow(*note), 0);
            let own = if index.is_multiple_of(2) { 0.5 } else { 0.25 };
            assert!((gain - own).abs() < 1e-4, "{index}: {gain}");
        }
        let between = narrow(libm::sqrt(notes[4] * notes[5]));
        assert!((saw(&levels, between, 0) - 0.375).abs() < 1e-3);
        // Past the ends the gain holds; a shape never set is 1, a frame or table that is not there 0.
        assert_eq!(saw(&levels, 30_000.0, 0), 0.5);
        assert_eq!(saw(&levels, 5.0, 0), 0.25);
        let at = levels.level_at(440.0);
        assert_eq!(levels.gain((WaveFamily::Classic, 0), at, 0), 1.0);
        assert_eq!(levels.gain((WaveFamily::Classic, 4), at, 0), 0.0);
        assert_eq!(levels.gain((WaveFamily::Sync, 0), at, 0), 0.0);
        assert_eq!(levels.gain((WaveFamily::Classic, 3), at, TABLE_COUNT), 0.0);
    }

    #[test]
    fn a_gain_never_takes_the_table_read_past_its_ceiling() {
        let levels = levels();
        // Table 9 peaks at 2.5, so it is read at no more than 0.4 whatever the pitch's gain.
        let notes = reference_notes_hz(&harmonic_ladder());
        assert_eq!(saw(&levels, narrow(notes[10]), 9), 0.4);
        assert!((saw(&levels, narrow(notes[11]), 9) - 0.25).abs() < 1e-4);
        assert!((saw(&levels, narrow(notes[10]), 10) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn the_gain_moves_continuously_with_the_pitch() {
        let levels = levels();
        mt_proptest::check!(
            "levels_continuous_in_pitch",
            |source| f32::from(u16::try_from(source.usize_in(0, 9_000)).unwrap()),
            |&cents| {
                // A cent apart, anywhere from 16 Hz up past Nyquist.
                let at = |above: f32| saw(&levels, 16.0 * libm::exp2f(above / 1200.0), 0);
                (at(cents + 1.0) - at(cents)).abs() < 0.25 / 100.0
            }
        );
    }

    #[test]
    fn a_family_has_rows_once_allocated() {
        let mut levels = Levels::new();
        levels.allocate(WaveFamily::Formant);
        levels.set((WaveFamily::Formant, 7), 0, (0.5, 1.0));
        let at = levels.level_at(30_000.0);
        assert_eq!(levels.gain((WaveFamily::Formant, 7), at, 0), 0.5);
        assert_eq!(levels.gain((WaveFamily::Formant, 8), at, 0), 0.0);
    }
}
