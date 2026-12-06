//! The two fades that end a voice without an envelope: the gate, for a voice no envelope feeds the
//! level of, and the steal, for a voice a new note takes.

use crate::movers::LevelFeed;

/// The fade-out after a note-off of a voice no envelope feeds the level of: short enough to be
/// a gate, long enough not to click.
const GATE_FADE_SECONDS: f32 = 0.005;

/// A voice's fades, each a factor from 1 down to 0.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fades {
    /// The factor a gated voice fades out by after its note-off.
    gate: f32,
    /// How far the gate falls each sample once the note is off.
    gate_step: f32,
    /// The factor a stolen voice fades out by.
    steal: f32,
    /// How far the steal falls each sample, while the voice is being stolen.
    steal_step: Option<f32>,
}

impl Fades {
    pub(crate) fn new(sample_rate: f32) -> Self {
        Self {
            gate: 1.0,
            gate_step: 1.0 / (GATE_FADE_SECONDS * sample_rate).max(1.0),
            steal: 1.0,
            steal_step: None,
        }
    }

    /// Both fades back at 1: a note is starting.
    pub(crate) const fn restart(&mut self) {
        self.gate = 1.0;
        self.steal = 1.0;
        self.steal_step = None;
    }

    /// Starts the steal: the voice fades out over `samples`.
    pub(crate) fn start_steal(&mut self, samples: f32) {
        self.steal_step = Some(1.0 / samples.max(1.0));
    }

    /// Whether the note has faded out: a stolen voice when its fade is done, otherwise when the
    /// envelopes on the level have all finished (or, with none, once a note-off has faded it).
    pub(crate) fn finished(&self, feed: LevelFeed, released: bool) -> bool {
        if self.steal_step.is_some() {
            return self.steal <= 0.0;
        }
        match feed {
            LevelFeed::Envelopes { running } => !running,
            LevelFeed::Gate => released && self.gate <= 0.0,
        }
    }

    /// Moves the fades one sample, and gives the factor they put on the level. The gate counts
    /// only for a `gated` voice, and only falls once the note is `released`.
    pub(crate) fn next(&mut self, gated: bool, released: bool) -> f32 {
        if let Some(step) = self.steal_step {
            self.steal = (self.steal - step).max(0.0);
        }
        if !gated {
            return self.steal;
        }
        if released {
            self.gate = (self.gate - self.gate_step).max(0.0);
        }
        self.steal * self.gate
    }
}
