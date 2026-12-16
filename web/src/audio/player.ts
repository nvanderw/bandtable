// One playback: a piece fed to the synth a window at a time while it renders (plans/archive/player.md,
// P.4). The synth's queue holds a few thousand events and never grows, so scheduling a whole long
// piece at once would refuse its later notes; scheduling a few seconds ahead never does.
//
// Plain TypeScript with no browser API: the worklet owns one, and Node tests drive one over the
// real WASM module or over a fake synth.

import { type SynthNote, type TempoChange } from "../generated/synth_params.ts";
import { Schedule } from "./schedule.ts";

/** How far ahead of the render position notes are handed to the synth, in seconds. */
export const WINDOW_SECONDS = 4;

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

export class Player {
  private readonly synth: Synth;
  private readonly sampleRate: number;
  private schedule: Schedule<SynthNote> | undefined;
  private offset = 0;
  private frames = 0;
  private refusedCount = 0;
  private tempos: readonly TempoChange[] = [];
  private nextTempo = 0;

  constructor(synth: Synth, sampleRate: number) {
    this.synth = synth;
    this.sampleRate = sampleRate;
  }

  /** How many notes the synth refused in this playback. */
  public get refused(): number {
    return this.refusedCount;
  }

  /** The position of the next sample to render, in seconds of the piece. */
  public get position(): number {
    return this.offset + this.frames / this.sampleRate;
  }

  /**
   * Stops whatever was playing and plays `notes` (sorted by start) from `offset` seconds, with
   * the piece's `tempos` (sorted by start) for the delay's note values.
   */
  public play(notes: readonly SynthNote[], offset: number, tempos: readonly TempoChange[] = []): void {
    this.synth.stop();
    this.schedule = new Schedule(notes, offset);
    // The tempo in force at the offset applies from the first sample; later ones as they come due.
    const started = tempos.filter(tempo => tempo.start_seconds <= offset);
    const inForce = started.at(-1);
    this.tempos = tempos.filter(tempo => tempo.start_seconds > offset);
    this.nextTempo = 0;
    if (inForce !== undefined) {
      this.synth.scheduleTempo(0, inForce.seconds_per_quarter);
    }
    this.offset = offset;
    this.frames = 0;
    this.refusedCount = 0;
    this.feed();
  }

  /** Stops at once. */
  public stop(): void {
    this.schedule = undefined;
    this.tempos = [];
    this.synth.stop();
  }

  /** Hands the synth the notes due within the window, then renders the next block. */
  public render(left: Float32Array, right: Float32Array): void {
    this.feed();
    this.synth.render(left, right);
    this.frames += Math.min(left.length, right.length);
  }

  private feed(): void {
    const now = this.position;
    // Tempos are fed on their own: the last of them may come after the last note starts, and the
    // echoes of the final notes still follow it.
    for (let tempo = this.tempos[this.nextTempo]; tempo !== undefined && tempo.start_seconds < now + WINDOW_SECONDS;) {
      this.synth.scheduleTempo(Math.max(0, tempo.start_seconds - now), tempo.seconds_per_quarter);
      this.nextTempo += 1;
      tempo = this.tempos[this.nextTempo];
    }
    if (this.schedule === undefined) {
      return;
    }
    for (const note of this.schedule.take(now + WINDOW_SECONDS)) {
      // A note that is already sounding at the offset starts at once.
      const start = Math.max(0, note.start_seconds - now);
      const end = Math.max(start, note.end_seconds - now);
      if (!this.synth.schedule(note, start, end)) {
        this.refusedCount += 1;
      }
    }
    if (this.schedule.done) {
      this.schedule = undefined;
    }
  }
}
