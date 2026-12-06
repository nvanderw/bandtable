//! The effects between the dry mix and the master gain: the buses the patches' sends fill, the
//! chorus and the delay that read them, and their return into the dry mix.

use alloc::vec;
use alloc::vec::Vec;

use super::chorus::Chorus;
use super::delay::{Delay, DelaySettings};
use super::settings::EffectSettings;
use crate::patch::BusRamps;

/// The tempo before the first tempo event: 120 quarters a minute.
const DEFAULT_SECONDS_PER_QUARTER: f32 = 0.5;

/// A stereo bus a segment long.
#[derive(Clone, Debug)]
struct Bus {
    left: Vec<f32>,
    right: Vec<f32>,
    /// Whether anything was mixed into it in this segment.
    fed: bool,
}

impl Bus {
    fn new(length: usize) -> Self {
        Self {
            left: vec![0.0; length],
            right: vec![0.0; length],
            fed: false,
        }
    }

    fn begin(&mut self, length: usize) {
        self.fed = false;
        for channel in [&mut self.left, &mut self.right] {
            if let Some(used) = channel.get_mut(..length) {
                used.fill(0.0);
            }
        }
    }
}

/// Adds one voice's left and right samples to two channels, with gains ramped linearly from
/// `start` to `end` across the segment (`step` is one over the segment's length).
pub(crate) fn mix_into(
    (left, right): (&mut [f32], &mut [f32]),
    (voice_left, voice_right): (&[f32], &[f32]),
    (start, end, step): ([f32; 2], [f32; 2], f32),
) {
    let mut ramp = 0.0_f32;
    let [start_left, start_right] = start;
    let [end_left, end_right] = end;
    for (((out_left, out_right), sample_left), sample_right) in
        left.iter_mut().zip(right.iter_mut()).zip(voice_left).zip(voice_right)
    {
        ramp += step;
        let gain_left = start_left + (end_left - start_left) * ramp;
        let gain_right = start_right + (end_right - start_right) * ramp;
        *out_left += sample_left * gain_left;
        *out_right += sample_right * gain_right;
    }
}

/// Whether a bus's gains are not all zero at either end of a segment.
fn sends(start: [f32; 2], end: [f32; 2]) -> bool {
    start.iter().chain(&end).any(|gain| *gain > 0.0)
}

/// The two effects with their buses, settings and tempo.
#[derive(Clone, Debug)]
pub(crate) struct Rack {
    chorus: Chorus,
    delay: Delay,
    chorus_bus: Bus,
    delay_bus: Bus,
    settings: EffectSettings,
    seconds_per_quarter: f32,
}

impl Rack {
    /// Allocates the effects and their buses, each `segment` frames long.
    pub(crate) fn new(sample_rate: f32, segment: usize) -> Self {
        Self {
            chorus: Chorus::new(sample_rate),
            delay: Delay::new(sample_rate),
            chorus_bus: Bus::new(segment),
            delay_bus: Bus::new(segment),
            settings: EffectSettings::default(),
            seconds_per_quarter: DEFAULT_SECONDS_PER_QUARTER,
        }
    }

    pub(crate) const fn settings(&self) -> EffectSettings {
        self.settings
    }

    pub(crate) const fn set(&mut self, settings: EffectSettings) {
        self.settings = settings;
    }

    /// The tempo changes: the delay's time follows, gliding. A host checks it at the boundary; a
    /// tempo that is not positive and finite is ignored, so a bad one cannot reach the delay.
    pub(crate) fn set_tempo(&mut self, seconds_per_quarter: f32) {
        if seconds_per_quarter.is_finite() && seconds_per_quarter > 0.0 {
            self.seconds_per_quarter = seconds_per_quarter;
        }
    }

    /// The delay time wanted now, in seconds.
    pub(crate) fn delay_seconds(&self) -> f32 {
        self.settings.delay_quarters() * self.seconds_per_quarter
    }

    /// Empties the buses for a segment of `length` frames.
    pub(crate) fn begin(&mut self, length: usize) {
        self.chorus_bus.begin(length);
        self.delay_bus.begin(length);
    }

    /// Adds a voice to the sends of its patch: each bus gets it at its own gains, if they are not
    /// all zero.
    pub(crate) fn send(&mut self, voice: (&[f32], &[f32]), ramps: &BusRamps, step: f32) {
        let [_, (chorus_start, chorus_end), (delay_start, delay_end)] = *ramps;
        for (bus, start, end) in [
            (&mut self.chorus_bus, chorus_start, chorus_end),
            (&mut self.delay_bus, delay_start, delay_end),
        ] {
            if sends(start, end) {
                bus.fed = true;
                mix_into((&mut bus.left, &mut bus.right), voice, (start, end, step));
            }
        }
    }

    /// Runs the effects over the buses and adds what they return into `left` and `right`. An
    /// effect with nothing sent to it and nothing left ringing is skipped.
    pub(crate) fn add_returns(&mut self, left: &mut [f32], right: &mut [f32]) {
        let length = left.len().min(right.len());
        let settings = self.settings;
        if self.chorus.idle() {
            self.chorus.settle(settings.chorus_depth, settings.chorus_level);
        }
        if self.chorus.needed(self.chorus_bus.fed, length) {
            let tuning = (settings.chorus_rate_hz, settings.chorus_depth, settings.chorus_level);
            let input = self.chorus_bus.left.iter().zip(&self.chorus_bus.right);
            for ((out_left, out_right), (in_left, in_right)) in left.iter_mut().zip(right.iter_mut()).zip(input) {
                let [wet_left, wet_right] = self.chorus.process([*in_left, *in_right], tuning);
                *out_left += wet_left;
                *out_right += wet_right;
            }
        }
        let delay_settings = DelaySettings {
            seconds: self.delay_seconds(),
            feedback: settings.delay_feedback,
            tone_hz: settings.delay_tone_hz,
            ping_pong: settings.delay_ping_pong,
            level: settings.delay_level,
        };
        if !self.delay.needed(false) {
            // Idle: nothing is heard, so it takes its time and levels at once, and the first echo is
            // in time and at full level instead of gliding there.
            self.delay.settle(&delay_settings);
        }
        if self.delay.needed(self.delay_bus.fed) {
            let input = self.delay_bus.left.iter().zip(&self.delay_bus.right);
            for ((out_left, out_right), (in_left, in_right)) in left.iter_mut().zip(right.iter_mut()).zip(input) {
                let [echo_left, echo_right] = self.delay.process([*in_left, *in_right], &delay_settings);
                *out_left += echo_left;
                *out_right += echo_right;
            }
        }
    }

    /// Silences the effects and the tempo (the stop button).
    pub(crate) fn clear(&mut self) {
        self.chorus.clear();
        self.delay.clear();
        self.seconds_per_quarter = DEFAULT_SECONDS_PER_QUARTER;
    }
}
