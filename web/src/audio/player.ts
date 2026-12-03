// One playback: a piece fed to the synth a window at a time while it renders (plans/player.md,
// P.4). The synth's queue holds a few thousand events and never grows, so scheduling a whole long
// piece at once would refuse its later notes; scheduling a few seconds ahead never does.
//
// Plain TypeScript with no browser API: the worklet owns one, and Node tests drive one over the
// real WASM module or over a fake synth.

import { type PlaybackView } from "../generated/wire.ts";
import { Schedule } from "./schedule.ts";

/** How far ahead of the render position notes are handed to the synth, in seconds. */
export const WINDOW_SECONDS = 4;

/** What the player needs of the synth (`SynthEngine`, or a fake in tests). */
export interface Synth {
  /** Schedules a note relative to the next sample; false if refused. */
  schedule(note: PlaybackView, startSeconds: number, endSeconds: number): boolean;
  /** Stops every voice and drops every waiting event. */
  stop(): void;
  /** Renders the next block, both channels. */
  render(left: Float32Array, right: Float32Array): void;
}

export class Player {
  private readonly synth: Synth;
  private readonly sampleRate: number;
  private schedule: Schedule<PlaybackView> | undefined;
  private offset = 0;
  private frames = 0;
  private refusedCount = 0;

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

  /** Stops whatever was playing and plays `notes` (sorted by start) from `offset` seconds. */
  public play(notes: readonly PlaybackView[], offset: number): void {
    this.synth.stop();
    this.schedule = new Schedule(notes, offset);
    this.offset = offset;
    this.frames = 0;
    this.refusedCount = 0;
    this.feed();
  }

  /** Stops at once. */
  public stop(): void {
    this.schedule = undefined;
    this.synth.stop();
  }

  /** Hands the synth the notes due within the window, then renders the next block. */
  public render(left: Float32Array, right: Float32Array): void {
    this.feed();
    this.synth.render(left, right);
    this.frames += Math.min(left.length, right.length);
  }

  private feed(): void {
    if (this.schedule === undefined) {
      return;
    }
    const now = this.position;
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
