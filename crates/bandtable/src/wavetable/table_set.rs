//! The tables a stretch of audio is read from, with the crossfade of a switch of kernel
//! (plans/archive/player.md, P.13).

use super::tables::Wavetables;

/// The tables a stretch of audio is rendered from: the current set and, while a switch of kernel
/// is crossfading, the set being left.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TableSet<'a> {
    pub(crate) current: &'a Wavetables,
    pub(crate) leaving: Option<Fade<'a>>,
}

/// A crossfade from an older set to the current one. The weight of the current set rises by
/// `step` per sample and stops at 1.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fade<'a> {
    pub(crate) from: &'a Wavetables,
    /// The weight of the current set at the next sample.
    pub(crate) weight: f32,
    pub(crate) step: f32,
}

impl Fade<'_> {
    /// Moves to the next sample's weight.
    pub(crate) fn advance(&mut self) {
        self.weight = (self.weight + self.step).min(1.0);
    }
}

impl<'a> From<&'a Wavetables> for TableSet<'a> {
    /// A single set, with no crossfade.
    fn from(current: &'a Wavetables) -> Self {
        Self { current, leaving: None }
    }
}
