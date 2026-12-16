import { type SynthNote, type TempoChange } from "../generated/synth_params.ts";
/** What the main thread passes in `processorOptions`. */
export interface SynthProcessorOptions {
    readonly module: WebAssembly.Module;
    readonly sampleRate: number;
}
/** Messages from the main thread to the AudioWorklet processor. */
export type ToWorklet = {
    readonly type: "play";
    readonly notes: readonly SynthNote[];
    readonly tempos: readonly TempoChange[];
    readonly offsetSeconds: number;
} | {
    readonly type: "stop";
}
/** Sets one parameter of one patch (`synth_set_param`). */
 | {
    readonly type: "param";
    readonly patch: number;
    readonly param: number;
    readonly value: number;
}
/** Sets one reverb setting (`synth_set_reverb`). */
 | {
    readonly type: "reverb";
    readonly param: number;
    readonly value: number;
}
/** Sets one chorus or delay setting (`synth_set_effect`). */
 | {
    readonly type: "effect";
    readonly param: number;
    readonly value: number;
}
/** Asks for a summation kernel (`synth_set_kernel`). */
 | {
    readonly type: "kernel";
    readonly kernel: number;
};
/** Messages from the AudioWorklet processor to the main thread. */
export type FromWorklet = {
    readonly type: "started";
    readonly contextTime: number;
} | {
    readonly type: "stopped";
}
/** The kernel that is sounding now, sent first and again whenever a switch is done. */
 | {
    readonly type: "kernel";
    readonly active: number;
}
/** The synth refused notes in this playback: `count` so far. */
 | {
    readonly type: "refused";
    readonly count: number;
};
