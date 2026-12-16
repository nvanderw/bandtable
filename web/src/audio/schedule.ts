// Which notes to hand the synth next. The synth's event queue has a fixed capacity (it never
// allocates while rendering, docs/synth.md), so a piece is fed to it a window at a time instead of
// all at once (plans/archive/player.md, P.4). Plain logic over plain data, with no browser API.

import { type SynthNote } from "../generated/synth_params.ts";

/** What the schedule needs of a note: when it starts and ends, in seconds of the piece. */
export type Timed = Pick<SynthNote, "start_seconds" | "end_seconds">;

/**
 * The notes of one playback, from `offset` on, handed out in start order as the window moves.
 * A note that ended at or before the offset is never handed out; one that is still sounding at
 * the offset is.
 */
export class Schedule<T extends Timed> {
  private readonly notes: readonly T[];
  private readonly offset: number;
  private next = 0;

  /** `notes` must be sorted by start, as the server sends them. */
  constructor(notes: readonly T[], offset: number) {
    this.notes = notes;
    this.offset = offset;
  }

  /** Whether every note has been handed out. */
  public get done(): boolean {
    return this.next >= this.notes.length;
  }

  /** The notes not handed out yet that start before `until`, in start order. */
  public take(until: number): T[] {
    const due: T[] = [];
    for (;;) {
      const note = this.notes[this.next];
      if (note === undefined || note.start_seconds >= until) {
        return due;
      }
      this.next += 1;
      if (note.end_seconds > this.offset) {
        due.push(note);
      }
    }
  }
}
