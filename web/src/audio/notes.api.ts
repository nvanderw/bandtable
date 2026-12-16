// Notes and tempo changes of the synth for the audio tests, built in one place: the snake-case keys
// are the synth's own (`SynthNote`, `TempoChange`), and a `*.api.ts` file is where the lint allows them.

import { type SynthNote, type TempoChange } from "../generated/synth_params.ts";

/** Inputs for building a `SynthNote` in unit tests. */
export interface NoteOptions {
  readonly key: number;
  readonly startSeconds: number;
  readonly endSeconds: number;
  readonly frequencyHz?: number;
  readonly velocity?: number;
  readonly patch?: number;
}

/** A note of the synth, with A4 at half loudness on patch 0 unless the options say otherwise. */
export function synthNote(options: NoteOptions): SynthNote {
  return {
    key: options.key,
    start_seconds: options.startSeconds,
    end_seconds: options.endSeconds,
    frequency_hz: options.frequencyHz ?? 440,
    velocity: options.velocity ?? 0.5,
    patch: options.patch ?? 0,
  };
}

/** A tempo change of the synth. */
export function tempoChange(startSeconds: number, secondsPerQuarter: number): TempoChange {
  return { start_seconds: startSeconds, seconds_per_quarter: secondsPerQuarter };
}

/** A `{ start_seconds, end_seconds }` span with extra fields, for the schedule's tests. */
export function timedSpan<T extends object>(
  extra: T,
  startSeconds: number,
  endSeconds: number,
): T & Pick<SynthNote, "start_seconds" | "end_seconds"> {
  return { ...extra, start_seconds: startSeconds, end_seconds: endSeconds };
}
