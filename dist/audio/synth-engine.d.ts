import { type SynthNote } from "../generated/synth_params.ts";
/** The frames per render quantum: the largest block `synth_render` accepts. */
export declare const RENDER_QUANTUM = 128;
export declare class SynthEngine {
    private readonly exports;
    private readonly handle;
    private view;
    /**
     * Instantiates synchronously, which is the only way inside an AudioWorklet constructor. Refuses
     * a module built for another version of the ABI, rather than misreading it.
     */
    constructor(module: WebAssembly.Module, sampleRate: number);
    /**
     * Schedules a note, with its patch, to start and end `startSeconds` and `endSeconds` from the
     * next sample to be rendered. Returns false if the synth refused it (a full queue or a bad
     * argument).
     */
    schedule(note: SynthNote, startSeconds: number, endSeconds: number): boolean;
    /** Sets one parameter of one patch. Returns false if refused (unknown, or out of range). */
    setParam(patch: number, param: number, value: number): boolean;
    /** Sets one reverb setting (`REVERB_PARAMS`). Returns false if refused. */
    setReverb(param: number, value: number): boolean;
    /** Sets one chorus or delay setting (`EFFECT_PARAMS`). Returns false if refused. */
    setEffect(param: number, value: number): boolean;
    /**
     * Schedules a tempo change `startSeconds` from the next sample: the delay's note values follow
     * it. Returns false if refused (a full queue or a bad argument).
     */
    scheduleTempo(startSeconds: number, secondsPerQuarter: number): boolean;
    /**
     * Asks for a summation kernel (`KERNELS`). The synth builds its tables over the next render
     * calls and crossfades to them, so the sound changes after about a second; `kernel()` reports
     * the switch when it is done. Returns false if refused (an unknown number).
     */
    setKernel(kernel: number): boolean;
    /** The number of the kernel that is sounding now. */
    kernel(): number;
    /**
     * Asks for a kernel and renders silent quanta until it is in use, so a waveform preview drawn
     * next shows it. Nothing sounds on an engine nobody plays, so this is only a way to run the
     * build. Gives up after `limit` quanta; returns whether the kernel is in use.
     */
    settleKernel(kernel: number, limit?: number): boolean;
    /**
     * One cycle of the wavetable at `morph` (0 sine to 3 saw), as `samples` values, drawn by the
     * synth itself so the page needs no knowledge of the shapes. Empty if refused.
     */
    wavePreview(morph: number, samples: number, pulseWidth?: number, family?: number): Float32Array;
    /**
     * The filter's response in decibels at `samples` frequencies spaced evenly on a log scale from
     * 20 Hz to 20 kHz, computed by the synth. Empty if refused (a setting out of range).
     */
    filterResponse(setting: {
        mode: number;
        cutoffHz: number;
        resonance: number;
    }, samples: number): Float32Array;
    /** `count` samples at `pointer` in the WASM memory, copied; empty for a null pointer. */
    private copyFrom;
    /** Stops every voice at once. */
    stop(): void;
    /**
     * Renders into `left` and `right`, at most one quantum. The WASM memory never grows after
     * `synth_new`, but the view is re-created if it ever does, because a growth detaches the old one.
     */
    render(left: Float32Array, right: Float32Array): void;
}
