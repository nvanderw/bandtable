//! A voice's glide: how far, in semitones, its pitch is from the frequency its note started at.
//!
//! A legato note moves the pitch to another note's. The glide is linear in log frequency (so in
//! semitones) and takes the same time whatever the interval, so it arrives on time.

/// The glide of one voice.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glide {
    current: f32,
    target: f32,
    /// How far the glide moves each sample.
    step: f32,
}

impl Glide {
    /// Back at the note's own pitch, as a new note starts.
    pub(crate) const fn reset(&mut self) {
        self.current = 0.0;
        self.target = 0.0;
        self.step = 0.0;
    }

    /// Aims at `target` semitones from the note's pitch: at once, or over `samples`.
    pub(crate) fn aim(&mut self, target: f32, samples: Option<f32>) {
        self.target = target;
        if let Some(samples) = samples {
            self.step = (target - self.current).abs() / samples.max(1.0);
        } else {
            self.current = target;
            self.step = 0.0;
        }
    }

    /// Moves one sample toward the target and gives the pitch, in semitones.
    pub(crate) fn next(&mut self) -> f32 {
        if self.current < self.target {
            self.current = (self.current + self.step).min(self.target);
        } else if self.current > self.target {
            self.current = (self.current - self.step).max(self.target);
        }
        self.current
    }

    /// The most the glide can raise the pitch, now or when it has arrived, for the band limit.
    pub(crate) const fn reach(&self) -> f32 {
        self.current.max(self.target).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_takes_the_same_number_of_samples_for_any_interval_and_never_overshoots() {
        for interval in [-24.0_f32, -1.0, 0.5, 7.0, 36.0] {
            let mut glide = Glide::default();
            glide.aim(interval, Some(100.0));
            let mut last = 0.0;
            let mut samples = 0;
            while (glide.next() - interval).abs() > 1e-6 && samples < 1000 {
                let now = glide.current;
                assert!((now - last).abs() <= interval.abs() / 100.0 + 1e-5);
                assert!(now.abs() <= interval.abs() + 1e-5, "no overshoot");
                last = now;
                samples += 1;
            }
            assert!((99..=101).contains(&samples), "{interval}: {samples}");
        }
    }

    #[test]
    fn no_time_is_a_jump_and_the_reach_covers_the_way_up() {
        let mut glide = Glide::default();
        glide.aim(12.0, None);
        assert_eq!(glide.next().to_bits(), 12.0_f32.to_bits());
        glide.aim(-5.0, Some(10.0));
        assert!((glide.reach() - 12.0).abs() < 1e-6);
        glide.reset();
        assert_eq!(glide.reach().to_bits(), 0.0_f32.to_bits());
    }
}
