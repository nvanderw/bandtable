import { type SynthNote, type TempoChange } from "../generated/synth_params.ts";
/** Where the synth's files are served, and what follows the synth in the audio graph. */
export interface TransportOptions {
    /** The address of the WASM module. */
    readonly moduleUrl: string;
    /** The address of the worklet file (`bandtable/worklet.js`: `synth-worklet.ts` built to one file). */
    readonly workletUrl: string;
    /**
     * Connects the synth's stereo output onward. Called once, when the audio starts; by default it
     * connects the output to the context's destination.
     */
    readonly connect?: (output: AudioNode, context: AudioContext) => void;
}
/** One patch setting sent to the synth (`synth_set_param`). */
export interface PatchSetting {
    readonly patch: number;
    readonly param: number;
    readonly value: number;
}
/** Every setting the transport has sent to the synth, as it stood when asked. */
export interface SynthSettings {
    /** The kernel asked for (a number in `KERNELS`), if one was. */
    readonly kernel: number | undefined;
    /** Every reverb setting sent, by number. */
    readonly reverb: ReadonlyMap<number, number>;
    /** Every chorus and delay setting sent, by number. */
    readonly effects: ReadonlyMap<number, number>;
    /** Every patch setting sent, the last value of each. */
    readonly params: readonly PatchSetting[];
}
export declare class Transport {
    private readonly options;
    private running;
    private starting;
    /** Monotonic generation incremented on play/stop/finish so superseded cold starts do not fire. */
    private playGeneration;
    /** The context time at which score time `offset` is heard, while playing. */
    private startedAt;
    private offset;
    private requested;
    private notes;
    private tempos;
    /** Every patch parameter set so far, by patch and parameter, so a new worklet gets them too. */
    private readonly params;
    /** Every reverb setting set so far, by number, likewise. */
    private readonly reverb;
    /** Every chorus and delay setting set so far, by number, likewise. */
    private readonly effects;
    /** The summation kernel asked for last (its number), sent again to a new worklet. */
    private kernel;
    private changes;
    /** Called when the synth refuses notes, with how many so far in this playback. */
    onRefused: (count: number) => void;
    /** Called with the number of the summation kernel that is sounding, when it is known or changes. */
    onKernel: (active: number) => void;
    constructor(options: TransportOptions);
    /** Whether playing has been asked for and not stopped (the first notes may still be loading). */
    get playing(): boolean;
    /**
     * The playhead in seconds of score time. While stopped it is where playback will start. The
     * output latency is subtracted so the playhead matches what is heard, not what is rendered.
     */
    position(): number;
    /** Moves the playhead. While playing, playback jumps there and carries on. */
    seek(seconds: number): void;
    /**
     * Swaps in a new performance of the same piece (another tempo) with the playhead at `seconds`
     * of it. While playing, playback carries on from there with the new notes.
     */
    replace(notes: readonly SynthNote[], tempos: readonly TempoChange[], seconds: number): void;
    /** Starts playing `notes` from the current start point. */
    play(notes: readonly SynthNote[], tempos: readonly TempoChange[]): Promise<void>;
    private postPlay;
    /** Stops at once and keeps the playhead where it was, so `play` resumes from there. */
    stop(): void;
    /** Goes back to the start and stops. */
    rewind(): void;
    /**
     * The piece has ended: back to the start, but the synth is not cleared, so the last notes'
     * release (and any reverb) rings out instead of being cut.
     */
    finish(): void;
    /**
     * Sets one parameter of one synth patch (`synth_set_param`). Kept, and sent again if the audio
     * starts later, so the synth always has every setting.
     */
    setParam(patch: number, param: number, value: number): void;
    /** Sets one reverb setting (`synth_set_reverb`), kept and sent again to a new worklet. */
    setReverb(param: number, value: number): void;
    /** Sets one chorus or delay setting (`synth_set_effect`), kept and sent again to a new worklet. */
    setEffect(param: number, value: number): void;
    /** Asks for a summation kernel (`synth_set_kernel`), kept and sent again to a new worklet. */
    setKernel(kernel: number): void;
    /**
     * How many settings have been sent to the synth. It changes whenever the sound does, so
     * anything made from `settings()` can be refreshed exactly when it has to be.
     */
    get settingsVersion(): number;
    /** A copy of every setting sent to the synth so far: everything that makes the sound but the notes. */
    settings(): SynthSettings;
    private post;
    private ensureRunning;
    private startAudio;
    private receive;
}
