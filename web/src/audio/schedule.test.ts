import { describe, expect, it } from 'vitest';
import { check, type Seeded } from '../testing/seeded';
import { Schedule, type Timed } from './schedule';

interface Note extends Timed {
  readonly id: number;
}

function notes(random: Seeded): Note[] {
  const count = random.integer(0, 80);
  const generated: Note[] = [];
  for (let id = 0; id < count; id += 1) {
    const start = random.integer(0, 40) / 4;
    generated.push({ id, start_seconds: start, end_seconds: start + random.integer(0, 12) / 4 });
  }
  return generated.sort((a, b) => a.start_seconds - b.start_seconds || a.id - b.id);
}

describe('the schedule', () => {
  it('hands out what starts before the window’s end, and skips what ended before the offset', () => {
    const list: Note[] = [
      { id: 0, start_seconds: 0, end_seconds: 1 },
      { id: 1, start_seconds: 0.5, end_seconds: 3 },
      { id: 2, start_seconds: 2, end_seconds: 2.5 },
      { id: 3, start_seconds: 6, end_seconds: 7 },
    ];
    const schedule = new Schedule(list, 2);
    expect(schedule.take(2).map((note) => note.id)).toEqual([1]);
    expect(schedule.take(6).map((note) => note.id)).toEqual([2]);
    expect(schedule.done).toBe(false);
    expect(schedule.take(6.5).map((note) => note.id)).toEqual([3]);
    expect(schedule.done).toBe(true);
    expect(schedule.take(100)).toEqual([]);
  });

  it('delivers every note that ends after the offset exactly once, in start order, whatever the windows', () => {
    check(
      300,
      (random) => {
        const offset = random.integer(0, 44) / 4;
        // Window ends that only move forward, by any amount (including not at all).
        const ends: number[] = [];
        let end = offset;
        const steps = random.integer(0, 30);
        for (let step = 0; step < steps; step += 1) {
          end += random.integer(0, 8) / 4;
          ends.push(end);
        }
        return { list: notes(random), offset, ends };
      },
      ({ list, offset, ends }) => {
        const schedule = new Schedule(list, offset);
        const delivered: Note[] = [];
        for (const end of ends) {
          for (const note of schedule.take(end)) {
            // Nothing is handed out early: it starts before the window's end.
            expect(note.start_seconds).toBeLessThan(end);
            delivered.push(note);
          }
        }
        delivered.push(...schedule.take(Infinity));
        expect(schedule.done).toBe(true);
        expect(delivered.map((note) => note.id)).toEqual(
          list.filter((note) => note.end_seconds > offset).map((note) => note.id),
        );
      },
    );
  });
});
