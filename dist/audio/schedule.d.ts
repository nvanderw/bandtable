import { type SynthNote } from "../generated/synth_params.ts";
/** What the schedule needs of a note: when it starts and ends, in seconds of the piece. */
export type Timed = Pick<SynthNote, "start_seconds" | "end_seconds">;
/**
 * The notes of one playback, from `offset` on, handed out in start order as the window moves.
 * A note that ended at or before the offset is never handed out; one that is still sounding at
 * the offset is.
 */
export declare class Schedule<T extends Timed> {
    private readonly notes;
    private readonly offset;
    private next;
    /** `notes` must be sorted by start, as the server sends them. */
    constructor(notes: readonly T[], offset: number);
    /** Whether every note has been handed out. */
    get done(): boolean;
    /** The notes not handed out yet that start before `until`, in start order. */
    take(until: number): T[];
}
