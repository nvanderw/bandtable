//! The table itself: every patch setting, by number (`params.rs` has the types it is made of).

use super::params::{Group, ParamSpec, Scale};

/// A setting's number, key and label.
type Name = (u32, &'static str, &'static str);

const fn spec((id, key, label): Name, unit: &'static str, (min, max): (f32, f32), scale: Scale, group: Group) -> ParamSpec {
    ParamSpec {
        id,
        key,
        label,
        unit,
        min,
        max,
        scale,
        group,
    }
}

/// A time in seconds, logarithmic.
const fn time(name: Name, range: (f32, f32), group: Group) -> ParamSpec {
    spec(name, "s", range, Scale::Logarithmic, group)
}

/// A setting from 0 to 1, with no unit.
const fn fraction(name: Name, group: Group) -> ParamSpec {
    spec(name, "", (0.0, 1.0), Scale::Linear, group)
}

/// A setting on a linear scale.
const fn linear(name: Name, unit: &'static str, range: (f32, f32), group: Group) -> ParamSpec {
    spec(name, unit, range, Scale::Linear, group)
}

/// One of `labels`, numbered from 0 to `last`.
const fn choice(name: Name, (labels, last): (&'static [&'static str], f32), group: Group) -> ParamSpec {
    spec(name, "", (0.0, last), Scale::Choice(labels), group)
}

/// The options of a curve setting, in the order of [`crate::Curve::value`].
const CURVES: &[&str] = &["Linear", "Exponential"];

/// The names of the filter's modes, in the order of [`crate::FilterMode::value`].
const FILTER_MODES: &[&str] = &["Off", "Low-pass", "Band-pass", "High-pass"];

/// The names of the LFO shapes, in the order of [`crate::LfoShape::value`].
const LFO_SHAPES: &[&str] = &["Sine", "Triangle", "Square", "Saw", "Sample and hold"];

/// The names of the modulation sources, in the order of [`crate::Source::value`].
const SOURCES: &[&str] = &[
    "None",
    "Loudness envelope",
    "Wavetable envelope",
    "Filter envelope",
    "LFO 1",
    "LFO 2",
    "Velocity",
    "Key",
    "Random",
];

/// The names of the modulation targets, in the order of [`crate::Target::value`] (and `TARGETS`).
const TARGET_NAMES: &[&str] = &[
    "Pitch",
    "Wavetable",
    "Pulse width",
    "Cutoff",
    "Resonance",
    "Noise",
    "Level",
    "Pan",
];

/// One slot's source: a choice of the sources.
const fn slot_source(name: Name) -> ParamSpec {
    choice(name, (SOURCES, 8.0), Group::Modulation)
}

/// One slot's amount: a signed value whose small amounts get most of a control's travel.
const fn slot_amount(name: Name) -> ParamSpec {
    spec(name, "", (-1.0, 1.0), Scale::Bipolar, Group::Modulation)
}

/// One slot's target: a choice of the targets.
const fn slot_target(name: Name) -> ParamSpec {
    choice(name, (TARGET_NAMES, 7.0), Group::Modulation)
}

/// Every patch setting, by number.
pub const PATCH_PARAMS: [ParamSpec; 56] = [
    linear((0, "gain", "Gain"), "", (0.0, 2.0), Group::Mix),
    linear((1, "pan", "Pan"), "", (-1.0, 1.0), Group::Mix),
    linear((2, "morph", "Wavetable"), "", (0.0, 3.0), Group::Wave),
    linear((3, "morph_depth", "Envelope depth"), "", (-3.0, 3.0), Group::Wave),
    time((4, "morph_attack", "Attack"), (0.001, 2.0), Group::MorphEnvelope),
    time((5, "morph_decay", "Decay"), (0.001, 5.0), Group::MorphEnvelope),
    fraction((6, "morph_sustain", "Sustain"), Group::MorphEnvelope),
    time((7, "morph_release", "Release"), (0.001, 5.0), Group::MorphEnvelope),
    spec((8, "lfo_rate", "Rate"), "Hz", (0.1, 20.0), Scale::Logarithmic, Group::Lfo),
    linear((9, "lfo_depth", "Depth"), "", (0.0, 1.5), Group::Lfo),
    time((10, "amp_attack", "Attack"), (0.001, 2.0), Group::Amplitude),
    time((11, "amp_decay", "Decay"), (0.001, 5.0), Group::Amplitude),
    fraction((12, "amp_sustain", "Sustain"), Group::Amplitude),
    time((13, "amp_release", "Release"), (0.005, 5.0), Group::Amplitude),
    choice((14, "amp_curve", "Curve"), (CURVES, 1.0), Group::Amplitude),
    choice((15, "morph_curve", "Curve"), (CURVES, 1.0), Group::MorphEnvelope),
    choice((16, "filter_mode", "Mode"), (FILTER_MODES, 3.0), Group::Filter),
    spec(
        (17, "filter_cutoff", "Cutoff"),
        "Hz",
        (20.0, 20_000.0),
        Scale::Logarithmic,
        Group::Filter,
    ),
    fraction((18, "filter_resonance", "Resonance"), Group::Filter),
    fraction((19, "filter_key_track", "Key tracking"), Group::Filter),
    linear((20, "filter_velocity", "Velocity"), "oct", (-4.0, 4.0), Group::Filter),
    time((21, "filter_attack", "Attack"), (0.001, 2.0), Group::Filter),
    time((22, "filter_decay", "Decay"), (0.001, 5.0), Group::Filter),
    fraction((23, "filter_sustain", "Sustain"), Group::Filter),
    time((24, "filter_release", "Release"), (0.005, 5.0), Group::Filter),
    choice((25, "filter_curve", "Curve"), (CURVES, 1.0), Group::Filter),
    linear((26, "filter_env_depth", "Envelope depth"), "oct", (-8.0, 8.0), Group::Filter),
    linear((27, "pulse_width", "Pulse width"), "", (0.05, 0.95), Group::Wave),
    spec((28, "unison", "Copies"), "", (1.0, 7.0), Scale::Integer, Group::Unison),
    linear((29, "unison_detune", "Detune"), "ct", (0.0, 50.0), Group::Unison),
    fraction((30, "unison_spread", "Spread"), Group::Unison),
    fraction((31, "noise", "Noise"), Group::Wave),
    choice((32, "lfo_shape", "Shape"), (LFO_SHAPES, 4.0), Group::Lfo),
    spec((33, "lfo2_rate", "Rate"), "Hz", (0.05, 20.0), Scale::Logarithmic, Group::Lfo2),
    choice((34, "lfo2_shape", "Shape"), (LFO_SHAPES, 4.0), Group::Lfo2),
    linear((35, "lfo2_fade", "Fade in"), "s", (0.0, 5.0), Group::Lfo2),
    slot_source((36, "mod1_source", "Source 1")),
    slot_amount((37, "mod1_amount", "Amount 1")),
    slot_target((38, "mod1_target", "Target 1")),
    slot_source((39, "mod2_source", "Source 2")),
    slot_amount((40, "mod2_amount", "Amount 2")),
    slot_target((41, "mod2_target", "Target 2")),
    slot_source((42, "mod3_source", "Source 3")),
    slot_amount((43, "mod3_amount", "Amount 3")),
    slot_target((44, "mod3_target", "Target 3")),
    slot_source((45, "mod4_source", "Source 4")),
    slot_amount((46, "mod4_amount", "Amount 4")),
    slot_target((47, "mod4_target", "Target 4")),
    slot_source((48, "mod5_source", "Source 5")),
    slot_amount((49, "mod5_amount", "Amount 5")),
    slot_target((50, "mod5_target", "Target 5")),
    slot_source((51, "mod6_source", "Source 6")),
    slot_amount((52, "mod6_amount", "Amount 6")),
    slot_target((53, "mod6_target", "Target 6")),
    fraction((54, "chorus_send", "Chorus send"), Group::Mix),
    fraction((55, "delay_send", "Delay send"), Group::Mix),
];
