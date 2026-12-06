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

/// The names of the voice modes, in the order of [`crate::VoiceMode::value`].
const VOICE_MODES: &[&str] = &["Poly", "Mono", "Legato"];

/// The names of the wave families, in the order of [`crate::WaveFamily::value`].
const WAVE_FAMILIES: &[&str] = &["Classic", "Sync", "Formant", "Tilt"];

/// The options of an envelope's or an LFO's switch.
const ON_OFF: &[&str] = &["Off", "On"];

/// The names of the filter's modes, in the order of [`crate::FilterMode::value`].
const FILTER_MODES: &[&str] = &["Off", "Low-pass", "Band-pass", "High-pass"];

/// The names of the LFO shapes, in the order of [`crate::LfoShape::value`].
const LFO_SHAPES: &[&str] = &["Sine", "Triangle", "Square", "Saw", "Sample and hold"];

/// The names of the modulation sources, in the order of [`crate::Source::value`].
const SOURCES: &[&str] = &[
    "None",
    "Envelope 1",
    "Envelope 2",
    "Envelope 3",
    "Envelope 4",
    "LFO 1",
    "LFO 2",
    "LFO 3",
    "LFO 4",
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
    "FM index",
];

/// One slot's source: a choice of the sources.
const fn slot_source(name: Name) -> ParamSpec {
    choice(name, (SOURCES, 11.0), Group::Modulation)
}

/// One slot's amount: a signed value whose small amounts get most of a control's travel.
const fn slot_amount(name: Name) -> ParamSpec {
    spec(name, "", (-1.0, 1.0), Scale::Bipolar, Group::Modulation)
}

/// One slot's target: a choice of the targets.
const fn slot_target(name: Name) -> ParamSpec {
    choice(name, (TARGET_NAMES, 8.0), Group::Modulation)
}

/// Every patch setting, by number.
pub const PATCH_PARAMS: [ParamSpec; 111] = [
    linear((0, "gain", "Gain"), "", (0.0, 2.0), Group::Mix),
    linear((1, "pan", "Pan"), "", (-1.0, 1.0), Group::Mix),
    linear((2, "morph", "Wavetable"), "", (0.0, 3.0), Group::Wave),
    linear((3, "pulse_width", "Pulse width"), "", (0.05, 0.95), Group::Wave),
    fraction((4, "noise", "Noise"), Group::Wave),
    fraction((5, "level", "Level"), Group::Level),
    choice((6, "filter_mode", "Mode"), (FILTER_MODES, 3.0), Group::Filter),
    spec(
        (7, "filter_cutoff", "Cutoff"),
        "Hz",
        (20.0, 20_000.0),
        Scale::Logarithmic,
        Group::Filter,
    ),
    fraction((8, "filter_resonance", "Resonance"), Group::Filter),
    fraction((9, "filter_key_track", "Key tracking"), Group::Filter),
    linear((10, "filter_velocity", "Velocity"), "oct", (-4.0, 4.0), Group::Filter),
    spec((11, "unison", "Copies"), "", (1.0, 7.0), Scale::Integer, Group::Unison),
    linear((12, "unison_detune", "Detune"), "ct", (0.0, 50.0), Group::Unison),
    fraction((13, "unison_spread", "Spread"), Group::Unison),
    choice((14, "eg1_on", "On"), (ON_OFF, 1.0), Group::Eg1),
    time((15, "eg1_attack", "Attack"), (0.001, 2.0), Group::Eg1),
    time((16, "eg1_decay", "Decay"), (0.001, 5.0), Group::Eg1),
    fraction((17, "eg1_sustain", "Sustain"), Group::Eg1),
    time((18, "eg1_release", "Release"), (0.005, 5.0), Group::Eg1),
    choice((19, "eg1_curve", "Curve"), (CURVES, 1.0), Group::Eg1),
    choice((20, "eg2_on", "On"), (ON_OFF, 1.0), Group::Eg2),
    time((21, "eg2_attack", "Attack"), (0.001, 2.0), Group::Eg2),
    time((22, "eg2_decay", "Decay"), (0.001, 5.0), Group::Eg2),
    fraction((23, "eg2_sustain", "Sustain"), Group::Eg2),
    time((24, "eg2_release", "Release"), (0.005, 5.0), Group::Eg2),
    choice((25, "eg2_curve", "Curve"), (CURVES, 1.0), Group::Eg2),
    choice((26, "eg3_on", "On"), (ON_OFF, 1.0), Group::Eg3),
    time((27, "eg3_attack", "Attack"), (0.001, 2.0), Group::Eg3),
    time((28, "eg3_decay", "Decay"), (0.001, 5.0), Group::Eg3),
    fraction((29, "eg3_sustain", "Sustain"), Group::Eg3),
    time((30, "eg3_release", "Release"), (0.005, 5.0), Group::Eg3),
    choice((31, "eg3_curve", "Curve"), (CURVES, 1.0), Group::Eg3),
    choice((32, "eg4_on", "On"), (ON_OFF, 1.0), Group::Eg4),
    time((33, "eg4_attack", "Attack"), (0.001, 2.0), Group::Eg4),
    time((34, "eg4_decay", "Decay"), (0.001, 5.0), Group::Eg4),
    fraction((35, "eg4_sustain", "Sustain"), Group::Eg4),
    time((36, "eg4_release", "Release"), (0.005, 5.0), Group::Eg4),
    choice((37, "eg4_curve", "Curve"), (CURVES, 1.0), Group::Eg4),
    choice((38, "lfo1_on", "On"), (ON_OFF, 1.0), Group::Lfo1),
    spec((39, "lfo1_rate", "Rate"), "Hz", (0.05, 20.0), Scale::Logarithmic, Group::Lfo1),
    choice((40, "lfo1_shape", "Shape"), (LFO_SHAPES, 4.0), Group::Lfo1),
    linear((41, "lfo1_fade", "Fade in"), "s", (0.0, 5.0), Group::Lfo1),
    choice((42, "lfo2_on", "On"), (ON_OFF, 1.0), Group::Lfo2),
    spec((43, "lfo2_rate", "Rate"), "Hz", (0.05, 20.0), Scale::Logarithmic, Group::Lfo2),
    choice((44, "lfo2_shape", "Shape"), (LFO_SHAPES, 4.0), Group::Lfo2),
    linear((45, "lfo2_fade", "Fade in"), "s", (0.0, 5.0), Group::Lfo2),
    choice((46, "lfo3_on", "On"), (ON_OFF, 1.0), Group::Lfo3),
    spec((47, "lfo3_rate", "Rate"), "Hz", (0.05, 20.0), Scale::Logarithmic, Group::Lfo3),
    choice((48, "lfo3_shape", "Shape"), (LFO_SHAPES, 4.0), Group::Lfo3),
    linear((49, "lfo3_fade", "Fade in"), "s", (0.0, 5.0), Group::Lfo3),
    choice((50, "lfo4_on", "On"), (ON_OFF, 1.0), Group::Lfo4),
    spec((51, "lfo4_rate", "Rate"), "Hz", (0.05, 20.0), Scale::Logarithmic, Group::Lfo4),
    choice((52, "lfo4_shape", "Shape"), (LFO_SHAPES, 4.0), Group::Lfo4),
    linear((53, "lfo4_fade", "Fade in"), "s", (0.0, 5.0), Group::Lfo4),
    slot_source((54, "mod1_source", "Source 1")),
    slot_amount((55, "mod1_amount", "Amount 1")),
    slot_target((56, "mod1_target", "Target 1")),
    slot_source((57, "mod2_source", "Source 2")),
    slot_amount((58, "mod2_amount", "Amount 2")),
    slot_target((59, "mod2_target", "Target 2")),
    slot_source((60, "mod3_source", "Source 3")),
    slot_amount((61, "mod3_amount", "Amount 3")),
    slot_target((62, "mod3_target", "Target 3")),
    slot_source((63, "mod4_source", "Source 4")),
    slot_amount((64, "mod4_amount", "Amount 4")),
    slot_target((65, "mod4_target", "Target 4")),
    slot_source((66, "mod5_source", "Source 5")),
    slot_amount((67, "mod5_amount", "Amount 5")),
    slot_target((68, "mod5_target", "Target 5")),
    slot_source((69, "mod6_source", "Source 6")),
    slot_amount((70, "mod6_amount", "Amount 6")),
    slot_target((71, "mod6_target", "Target 6")),
    slot_source((72, "mod7_source", "Source 7")),
    slot_amount((73, "mod7_amount", "Amount 7")),
    slot_target((74, "mod7_target", "Target 7")),
    slot_source((75, "mod8_source", "Source 8")),
    slot_amount((76, "mod8_amount", "Amount 8")),
    slot_target((77, "mod8_target", "Target 8")),
    slot_source((78, "mod9_source", "Source 9")),
    slot_amount((79, "mod9_amount", "Amount 9")),
    slot_target((80, "mod9_target", "Target 9")),
    slot_source((81, "mod10_source", "Source 10")),
    slot_amount((82, "mod10_amount", "Amount 10")),
    slot_target((83, "mod10_target", "Target 10")),
    slot_source((84, "mod11_source", "Source 11")),
    slot_amount((85, "mod11_amount", "Amount 11")),
    slot_target((86, "mod11_target", "Target 11")),
    slot_source((87, "mod12_source", "Source 12")),
    slot_amount((88, "mod12_amount", "Amount 12")),
    slot_target((89, "mod12_target", "Target 12")),
    slot_source((90, "mod13_source", "Source 13")),
    slot_amount((91, "mod13_amount", "Amount 13")),
    slot_target((92, "mod13_target", "Target 13")),
    slot_source((93, "mod14_source", "Source 14")),
    slot_amount((94, "mod14_amount", "Amount 14")),
    slot_target((95, "mod14_target", "Target 14")),
    slot_source((96, "mod15_source", "Source 15")),
    slot_amount((97, "mod15_amount", "Amount 15")),
    slot_target((98, "mod15_target", "Target 15")),
    slot_source((99, "mod16_source", "Source 16")),
    slot_amount((100, "mod16_amount", "Amount 16")),
    slot_target((101, "mod16_target", "Target 16")),
    fraction((102, "chorus_send", "Chorus send"), Group::Mix),
    fraction((103, "delay_send", "Delay send"), Group::Mix),
    fraction((104, "fm_level", "Level"), Group::Fm),
    spec((105, "fm_ratio", "Ratio"), "", (0.25, 16.0), Scale::Logarithmic, Group::Fm),
    linear((106, "fm_index", "Index"), "", (0.0, 10.0), Group::Fm),
    choice((107, "voice_mode", "Voices"), (VOICE_MODES, 2.0), Group::Unison),
    time((108, "glide", "Glide"), (0.005, 2.0), Group::Unison),
    fraction((109, "drift", "Drift"), Group::Unison),
    choice((110, "wave_family", "Family"), (WAVE_FAMILIES, 3.0), Group::Wave),
];
