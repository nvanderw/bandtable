//! Low-frequency oscillators: the shapes, and a phase accumulator that reads them.

use crate::noise::Noise;
use crate::oscillator::lookup;

/// The shape of an LFO.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LfoShape {
    /// A sine (today's LFO).
    #[default]
    Sine,
    /// A triangle.
    Triangle,
    /// A square.
    Square,
    /// A rising saw.
    Saw,
    /// A random value held for each cycle, drawn from the note's generator.
    SampleAndHold,
}

impl LfoShape {
    /// The shape a patch-table value names, read to the nearest whole number.
    #[must_use]
    pub const fn from_value(value: f32) -> Self {
        if value < 0.5 {
            Self::Sine
        } else if value < 1.5 {
            Self::Triangle
        } else if value < 2.5 {
            Self::Square
        } else if value < 3.5 {
            Self::Saw
        } else {
            Self::SampleAndHold
        }
    }

    /// Its value in the patch table.
    #[must_use]
    pub const fn value(self) -> f32 {
        match self {
            Self::Sine => 0.0,
            Self::Triangle => 1.0,
            Self::Square => 2.0,
            Self::Saw => 3.0,
            Self::SampleAndHold => 4.0,
        }
    }
}

/// The LFO's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LfoConfig {
    /// Cycles per second.
    pub rate_hz: f32,
    /// The shape.
    pub shape: LfoShape,
    /// How long the LFO takes to fade in after the note starts, in seconds (0 for no fade).
    pub fade_seconds: f32,
}

/// An LFO's phase, from 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Lfo {
    phase: f64,
    increment: f64,
    /// The value a sample-and-hold keeps until the cycle ends.
    held: f32,
}

impl Lfo {
    pub(crate) const fn new() -> Self {
        Self {
            phase: 0.0,
            increment: 0.0,
            held: 0.0,
        }
    }

    /// Starts a note's cycle: at phase zero, holding a first value from the note's generator.
    pub(crate) fn start(&mut self, noise: &mut Noise) {
        self.phase = 0.0;
        self.held = noise.next();
    }

    /// Takes a new rate; the phase is continuous, so nothing jumps.
    pub(crate) fn set_rate(&mut self, rate_hz: f32, sample_rate: f32) {
        self.increment = f64::from(rate_hz) / f64::from(sample_rate);
    }

    /// The value now, from −1 to 1, and moves on one sample. `sine` is the shared sine table.
    pub(crate) fn next(&mut self, shape: LfoShape, sine: &[f32], noise: &mut Noise) -> f32 {
        let value = match shape {
            LfoShape::Sine => lookup(sine, self.phase),
            LfoShape::Triangle => triangle(self.phase),
            LfoShape::Square => {
                if self.phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            LfoShape::Saw => crate::cast::narrow(2.0 * self.phase - 1.0),
            LfoShape::SampleAndHold => self.held,
        };
        self.phase += self.increment;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.held = noise.next();
        }
        value
    }
}

/// A triangle from 0 at phase 0, up to 1 a quarter later, down to −1, and back.
fn triangle(phase: f64) -> f32 {
    let value = if phase < 0.25 {
        4.0 * phase
    } else if phase < 0.75 {
        2.0 - 4.0 * phase
    } else {
        4.0 * phase - 4.0
    };
    crate::cast::narrow(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_stays_in_range_and_the_triangle_is_continuous() {
        bandtable_proptest::check_all!(
            "lfo_range",
            |source| (source.usize_in(0, 4), source.usize_in(1, 4000)),
            |&(shape, rate_thousandths)| {
                let shape = LfoShape::from_value(f32::from(u8::try_from(shape).unwrap_or(0)));
                let sine = [0.0_f32; 4];
                let mut noise = Noise::new(1, 1);
                let mut lfo = Lfo::default();
                lfo.start(&mut noise);
                lfo.set_rate(f32::from(u16::try_from(rate_thousandths).unwrap_or(1)) / 100.0, 48_000.0);
                (0..5000).all(|_| (-1.0..=1.0).contains(&lfo.next(shape, &sine, &mut noise)))
            }
        );
        let mut previous = triangle(0.0);
        for step in 1..1000_u16 {
            let value = triangle(f64::from(step) / 1000.0);
            assert!((value - previous).abs() < 0.0045, "{step}");
            previous = value;
        }
    }

    #[test]
    fn a_sample_and_hold_changes_only_when_the_cycle_ends() {
        let sine = [0.0_f32; 4];
        let mut noise = Noise::new(5, 9);
        let mut lfo = Lfo::default();
        lfo.start(&mut noise);
        lfo.set_rate(100.0, 48_000.0);
        let values: alloc::vec::Vec<f32> = (0..1200)
            .map(|_| lfo.next(LfoShape::SampleAndHold, &sine, &mut noise))
            .collect();
        // 100 Hz at 48 kHz is 480 samples a cycle: steady stretches, with the change at the end of
        // each (give or take a sample of rounding in the phase).
        assert!(values[..470].iter().all(|v| v.to_bits() == values[0].to_bits()));
        assert!(values[490..950].iter().all(|v| v.to_bits() == values[490].to_bits()));
        assert_ne!(values[0].to_bits(), values[490].to_bits());
    }
}
