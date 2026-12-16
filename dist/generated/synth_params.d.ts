/** The key of a group of settings (`bandtable::Group`). */
export type GroupKey = 'mix' | 'wave' | 'fm' | 'level' | 'unison' | 'filter' | 'eg1' | 'eg2' | 'eg3' | 'eg4' | 'lfo1' | 'lfo2' | 'lfo3' | 'lfo4' | 'modulation' | 'chorus' | 'delay';
/** A group of settings: one module of the sound editor. */
export interface ParamGroup {
    readonly key: GroupKey;
    readonly label: string;
}
/** Every group, in the order the editor shows its modules. */
export declare const PARAM_GROUPS: readonly ParamGroup[];
/** One setting of a synth patch (`bandtable::ParamSpec`). */
export interface ParamSpec {
    /** Its number in the C ABI (`synth_set_param`). */
    readonly id: number;
    /** A stable name for code and storage. */
    readonly key: string;
    readonly label: string;
    readonly unit: string;
    readonly min: number;
    readonly max: number;
    /** The synth's default. */
    readonly default: number;
    /** `integer` and `choice` take whole numbers only; a `choice`'s value is the number of one of its labels. */
    readonly scale: 'linear' | 'logarithmic' | 'bipolar' | 'integer' | 'choice';
    /** The names of a `choice`'s options, in order of value; empty for every other scale. */
    readonly labels: readonly string[];
    readonly group: GroupKey;
}
/** A named sound: a value for every setting except gain and pan. */
export interface Preset {
    readonly name: string;
    readonly values: Readonly<Record<string, number>>;
}
/** The C ABI version the page speaks (`bandtable_wasm::engine::ABI_VERSION`). */
export declare const SYNTH_ABI_VERSION = 15;
/** A note to play (`synth_schedule`; `bandtable_wasm::engine::NoteRequest`), in seconds of the piece. */
export interface SynthNote {
    /** The note's identity; a unison is two notes with two keys. */
    readonly key: number;
    readonly start_seconds: number;
    /** When it is released. */
    readonly end_seconds: number;
    readonly frequency_hz: number;
    /** Its loudness, 0 to 1. */
    readonly velocity: number;
    /** The patch it plays with, below `PATCH_COUNT`. */
    readonly patch: number;
}
/** A change of tempo (`synth_schedule_tempo`): the delay's note values follow it. */
export interface TempoChange {
    readonly start_seconds: number;
    /** How long a quarter note lasts from then on. */
    readonly seconds_per_quarter: number;
}
/** How many patches the synth has. */
export declare const PATCH_COUNT = 16;
/** The most samples a waveform preview has. */
export declare const PREVIEW_MAX = 512;
/** Every patch setting, by number. */
export declare const PATCH_PARAMS: readonly ParamSpec[];
/** The key of a section of the preset menu (`bandtable::PresetGroup`). */
export type PresetGroupKey = 'organ' | 'orchestral' | 'pads' | 'synth' | 'bells';
/** A section of the preset menu. */
export interface PresetGroup {
    readonly key: PresetGroupKey;
    readonly label: string;
}
/** A named sound and the section of the menu it is listed in. */
export interface SoundPreset extends Preset {
    readonly group: PresetGroupKey;
}
/** Every section of the preset menu, in its order. */
export declare const PRESET_GROUPS: readonly PresetGroup[];
/** The named sounds; the first is the default. */
export declare const PRESETS: readonly SoundPreset[];
/** One target of a modulation slot (`bandtable::TARGETS`); its number is its position. */
export interface ModulationTarget {
    readonly label: string;
    readonly unit: string;
    /** How far an amount of 1 moves it, in its own units. */
    readonly fullScale: number;
    /** Multiply `fullScale` by this to read it in `unit`. */
    readonly displayScale: number;
    /** The key of the setting it moves; empty if it has no control of its own. */
    readonly setting: string;
}
/** How many modulation slots a patch has. */
export declare const MODULATION_SLOTS = 16;
/** Every modulation target, by number. */
export declare const MODULATION_TARGETS: readonly ModulationTarget[];
/** One source of a modulation slot (`bandtable::SOURCES`); its number is its position. */
export interface ModulationSource {
    readonly label: string;
    /** The lowest and highest value it takes. */
    readonly low: number;
    readonly high: number;
    /** The key of the setting that switches it on (`eg1_on`), or empty for a source that is always there. */
    readonly switch: string;
}
/** Every modulation source, by number; the first is None. */
export declare const MODULATION_SOURCES: readonly ModulationSource[];
/** Every reverb setting, by number (`synth_set_reverb`); `enabled` is 0 or 1. */
export declare const REVERB_PARAMS: readonly ParamSpec[];
/** The named reverbs. */
export declare const REVERB_PRESETS: readonly Preset[];
/** Every chorus and delay setting, by number (`synth_set_effect`). */
export declare const EFFECT_PARAMS: readonly ParamSpec[];
/** A summation kernel of the wavetables (`bandtable::Kernel`). */
export interface KernelSpec {
    /** Its number in the C ABI (`synth_set_kernel`). */
    readonly id: number;
    /** A stable name for code, storage and links. */
    readonly key: string;
    readonly name: string;
    /** One line on how it sounds, for a tooltip. */
    readonly description: string;
}
/** Every summation kernel, by number; the first is the default. */
export declare const KERNELS: readonly KernelSpec[];
