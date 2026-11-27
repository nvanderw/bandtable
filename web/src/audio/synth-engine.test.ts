// Runs the real WASM module in Node, the way the worklet does. The module is built by
// `cargo xtask wasm` into public/, which is git-ignored, so the test is skipped (with a message)
// until it exists. `cargo xtask check` builds it before the web checks, so there it always runs.

import { existsSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { PlaybackView } from '../generated/wire';
import { Player } from './player';
import { RENDER_QUANTUM, SynthEngine } from './synth-engine';

const WASM = new URL('../../public/mt_synth.wasm', import.meta.url);
const built = existsSync(WASM);

function note(key: number, start: number, end: number, frequency: number): PlaybackView {
  return {
    key,
    start_seconds: start,
    end_seconds: end,
    frequency_hz: frequency,
    velocity: 0.8,
  };
}

function peak(samples: Float32Array): number {
  return samples.reduce((largest, sample) => Math.max(largest, Math.abs(sample)), 0);
}

describe.skipIf(!built)('SynthEngine over the real WASM module', () => {
  const sampleRate = 8000;

  function compiled(): WebAssembly.Module {
    return new WebAssembly.Module(readFileSync(WASM));
  }

  function engine(): Player {
    return new Player(new SynthEngine(compiled(), sampleRate), sampleRate);
  }

  function renderQuanta(synth: Player, count: number): Float32Array {
    const all = new Float32Array(count * RENDER_QUANTUM);
    for (let index = 0; index < count; index += 1) {
      const block = new Float32Array(RENDER_QUANTUM);
      synth.render(block);
      all.set(block, index * RENDER_QUANTUM);
    }
    return all;
  }

  it('needs no imports, because an AudioWorklet cannot provide any', () => {
    expect(WebAssembly.Module.imports(compiled())).toEqual([]);
  });

  it('is silent before a note starts and sounds after it, at the scheduled time', () => {
    const synth = engine();
    synth.play([note(1, 0.25, 1, 440)], 0);
    expect(synth.refused).toBe(0);
    // 0.25 s at 8 kHz is frame 2000, which is quantum 15.6: the first 15 quanta are silent.
    expect(peak(renderQuanta(synth, 15))).toBe(0);
    expect(peak(renderQuanta(synth, 10))).toBeGreaterThan(0.01);
  });

  it('starts at the offset: earlier notes are dropped and a sounding one starts at once', () => {
    const synth = engine();
    synth.play([note(1, 0, 1, 440), note(2, 0.5, 3, 660), note(3, 4, 5, 880)], 2);
    expect(synth.refused).toBe(0);
    // Note 2 is already sounding at offset 2, so the first quantum is not silent.
    expect(peak(renderQuanta(synth, 2))).toBeGreaterThan(0.01);
  });

  it('plays a piece far longer than the synth’s queue, because it schedules a window at a time', () => {
    const synth = engine();
    // 20,000 notes, five times the queue's 4,096 notes: all of them would not fit at once.
    const notes: PlaybackView[] = [];
    for (let key = 0; key < 20_000; key += 1) {
      notes.push(note(key, key * 0.005, key * 0.005 + 0.004, 440));
    }
    synth.play(notes, 0);
    // 99.2 s of the 100 s piece at 8 kHz is 6,200 quanta; the last of them still sound.
    const rendered = renderQuanta(synth, 6_200);
    expect(synth.refused).toBe(0);
    expect(peak(rendered.subarray(-RENDER_QUANTUM * 50))).toBeGreaterThan(0.01);
  });

  it('stops at once', () => {
    const synth = engine();
    synth.play([note(1, 0, 10, 440)], 0);
    renderQuanta(synth, 4);
    synth.stop();
    expect(peak(renderQuanta(synth, 1))).toBe(0);
  });

  it('keeps unisons as two notes and stays in range', () => {
    const synth = engine();
    synth.play([note(1, 0, 1, 440), note(2, 0, 1, 440)], 0);
    const samples = renderQuanta(synth, 20);
    expect(peak(samples)).toBeGreaterThan(0.01);
    expect(peak(samples)).toBeLessThanOrEqual(1);
  });

  it('refuses a note it cannot schedule instead of throwing', () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    expect(synth.schedule(note(1, 0, 1, 440), Number.NaN, 1)).toBe(false);
    expect(synth.schedule(note(1, 0, 1, 440), 0, 1)).toBe(true);
  });
});
