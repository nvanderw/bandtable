import { describe, expect, it } from "vitest";

import { type PlaybackView } from "../generated/wire.ts";
import { check } from "../testing/seeded.ts";
import { playbackNote, tempoChange } from "../testing/wire.api.ts";
import { Player, WINDOW_SECONDS, type Synth } from "./player.ts";

/** A synth that records what it was given, with each time made absolute (seconds of the piece). */
class Recorder implements Synth {
  public readonly scheduled: { key: number; start: number; end: number; at: number }[] = [];
  public now = 0;
  public stops = 0;
  public refuseAfter = Infinity;

  public schedule(event: PlaybackView, startSeconds: number, endSeconds: number): boolean {
    if (this.scheduled.length >= this.refuseAfter) {
      return false;
    }
    this.scheduled.push({
      key: event.key,
      start: this.now + startSeconds,
      end: this.now + endSeconds,
      at: this.now,
    });
    return true;
  }

  public readonly tempos: { at: number; start: number; secondsPerQuarter: number }[] = [];

  public scheduleTempo(startSeconds: number, secondsPerQuarter: number): boolean {
    this.tempos.push({ at: this.now, start: this.now + startSeconds, secondsPerQuarter });
    return true;
  }

  public stop(): void {
    this.stops += 1;
  }

  public render(): void {
    // Nothing to render: the test only watches what is scheduled.
  }
}

const RATE = 1000;

function note(key: number, start: number, end: number): PlaybackView {
  return playbackNote({ key, startSeconds: start, endSeconds: end });
}

/** Renders blocks of the given sizes, keeping the recorder's clock in step with the player's. */
function run(player: Player, recorder: Recorder, blocks: readonly number[]): void {
  for (const size of blocks) {
    recorder.now = player.position;
    player.render(new Float32Array(size), new Float32Array(size));
  }
}

describe("the player", () => {
  it("schedules every note once, at its own time, before it is due and at most a window ahead", () => {
    check(
      200,
      random => {
        const list: PlaybackView[] = [];
        const count = random.integer(0, 60);
        for (let key = 0; key < count; key += 1) {
          const start = random.integer(0, 200) / 10;
          list.push(note(key, start, start + random.integer(0, 30) / 10));
        }
        list.sort((a, b) => a.start_seconds - b.start_seconds);
        const blocks: number[] = [];
        for (let block = 0; block < 400; block += 1) {
          blocks.push(random.integer(1, 128));
        }
        return { list, offset: random.integer(0, 100) / 10, blocks };
      },
      ({ list, offset, blocks }) => {
        const recorder = new Recorder();
        const player = new Player(recorder, RATE);
        recorder.now = offset;
        player.play(list, offset);
        run(player, recorder, blocks);
        run(
          player,
          recorder,
          Array.from({ length: 300 }, () => 128),
        );
        const expected = list.filter(candidate => candidate.end_seconds > offset);
        expect(recorder.scheduled.map(entry => entry.key)).toEqual(expected.map(n => n.key));
        for (const [index, entry] of recorder.scheduled.entries()) {
          const source = expected[index];
          if (source === undefined) {
            throw new Error("more scheduled than expected");
          }
          // At its own time (or at once, if it was already sounding at the offset).
          expect(entry.start).toBeCloseTo(Math.max(source.start_seconds, entry.at), 9);
          expect(entry.end).toBeCloseTo(Math.max(source.end_seconds, entry.start), 9);
          // Never late, and never more than a window early.
          expect(entry.at).toBeLessThanOrEqual(Math.max(source.start_seconds, offset) + 1e-9);
          expect(source.start_seconds - entry.at).toBeLessThan(WINDOW_SECONDS + 1e-9);
        }
        expect(player.refused).toBe(0);
      },
    );
  });

  it("counts refused notes, and starts again from zero on the next play", () => {
    const recorder = new Recorder();
    recorder.refuseAfter = 2;
    const player = new Player(recorder, RATE);
    player.play([note(1, 0, 1), note(2, 0, 1), note(3, 0, 1), note(4, 1, 2)], 0);
    expect(player.refused).toBe(2);
    recorder.refuseAfter = Infinity;
    player.play([note(1, 0, 1)], 0);
    expect(player.refused).toBe(0);
    expect(recorder.stops).toBe(2);
  });

  it("sends the tempo in force at the offset at once, and later tempos as they come due", () => {
    const recorder = new Recorder();
    const player = new Player(recorder, RATE);
    const tempos = [tempoChange(0, 0.5), tempoChange(3, 0.4), tempoChange(20, 0.3)];
    player.play([note(1, 0, 1)], 5, tempos);
    expect(recorder.tempos).toEqual([{ at: 0, start: 0, secondsPerQuarter: 0.4 }]);
    player.stop();
    recorder.tempos.length = 0;
    player.play([note(1, 0, 1), note(2, 30, 31)], 0, tempos);
    // The window reaches 4 s at the start: the second tempo is in it, the third is not.
    expect(recorder.tempos.map(entry => entry.secondsPerQuarter)).toEqual([0.5, 0.4]);
    expect(recorder.tempos[1]?.start).toBe(3);
  });

  it("still sends a tempo that comes after the last note has been handed over", () => {
    const recorder = new Recorder();
    const player = new Player(recorder, RATE);
    player.play([note(1, 0, 1)], 0, [tempoChange(10, 0.8)]);
    expect(recorder.tempos).toEqual([]);
    run(
      player,
      recorder,
      Array.from({ length: 80 }, () => 128),
    );
    expect(recorder.tempos.map(entry => entry.start)).toEqual([10]);
  });

  it("schedules nothing after stop", () => {
    const recorder = new Recorder();
    const player = new Player(recorder, RATE);
    player.play([note(1, 0, 1), note(2, 10, 11)], 0);
    player.stop();
    run(
      player,
      recorder,
      Array.from({ length: 200 }, () => 128),
    );
    expect(recorder.scheduled.map(entry => entry.key)).toEqual([1]);
  });
});
