import { type SynthNote, type TempoChange } from "../generated/synth_params.ts";
/** How far ahead of the render position notes are handed to the synth, in seconds. */
export declare const WINDOW_SECONDS = 4;
/** What the player needs of the synth (`SynthEngine`, or a fake in tests). */
export interface Synth {
    /** Schedules a note relative to the next sample; false if refused. */
    schedule(note: SynthNote, startSeconds: number, endSeconds: number): boolean;
    /** Schedules a tempo change relative to the next sample; false if refused. */
    scheduleTempo(startSeconds: number, secondsPerQuarter: number): boolean;
    /** Stops every voice and drops every waiting event. */
    stop(): void;
    /** Renders the next block, both channels. */
    render(left: Float32Array, right: Float32Array): void;
}
export declare class Player {
    private readonly synth;
    private readonly sampleRate;
    private schedule;
    private offset;
    private frames;
    private refusedCount;
    private tempos;
    private nextTempo;
    constructor(synth: Synth, sampleRate: number);
    /** How many notes the synth refused in this playback. */
    get refused(): number;
    /** The position of the next sample to render, in seconds of the piece. */
    get position(): number;
    /**
     * Stops whatever was playing and plays `notes` (sorted by start) from `offset` seconds, with
     * the piece's `tempos` (sorted by start) for the delay's note values.
     */
    play(notes: readonly SynthNote[], offset: number, tempos?: readonly TempoChange[]): void;
    /** Stops at once. */
    stop(): void;
    /** Hands the synth the notes due within the window, then renders the next block. */
    render(left: Float32Array, right: Float32Array): void;
    private feed;
}
