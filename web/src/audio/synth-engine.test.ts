// Runs the real WASM module in Node, the way the worklet does. The module is built by
// `cargo xtask wasm` into public/, which is git-ignored, so the test is skipped (with a message)
// until it exists. `cargo xtask check` builds it before the web checks, so there it always runs.

import { existsSync, readFileSync } from "node:fs";

import { describe, expect, it } from "vitest";

import { KERNELS, PATCH_PARAMS } from "../generated/synth_params.ts";
import { type PlaybackView } from "../generated/wire.ts";
import { playbackNote } from "../testing/wire.api.ts";
import { Player } from "./player.ts";
import { RENDER_QUANTUM, SynthEngine } from "./synth-engine.ts";

/** A setting's number in the generated table. */
function param(key: string): number {
  const found = PATCH_PARAMS.find(spec => spec.key === key);
  if (found === undefined) {
    throw new Error(`no setting ${key}`);
  }
  return found.id;
}

const PARAM_GAIN = param("gain");
const PARAM_PAN = param("pan");

const WASM = new URL("../../public/mt_synth.wasm", import.meta.url);
const built = existsSync(WASM);

function note(key: number, start: number, end: number, frequency: number, patch = 0): PlaybackView {
  return playbackNote({
    key,
    startSeconds: start,
    endSeconds: end,
    frequencyHz: frequency,
    velocity: 0.8,
    patch,
  });
}

function peak(samples: Float32Array): number {
  let largest = 0;
  for (const sample of samples) {
    largest = Math.max(largest, Math.abs(sample));
  }
  return largest;
}

function compiled(): WebAssembly.Module {
  return new WebAssembly.Module(readFileSync(WASM));
}

/** Both channels of `count` quanta. */
function renderStereo(
  synth: { render(left: Float32Array, right: Float32Array): void },
  count: number,
): { left: Float32Array; right: Float32Array } {
  const left = new Float32Array(count * RENDER_QUANTUM);
  const right = new Float32Array(count * RENDER_QUANTUM);
  for (let index = 0; index < count; index += 1) {
    const blockLeft = new Float32Array(RENDER_QUANTUM);
    const blockRight = new Float32Array(RENDER_QUANTUM);
    synth.render(blockLeft, blockRight);
    left.set(blockLeft, index * RENDER_QUANTUM);
    right.set(blockRight, index * RENDER_QUANTUM);
  }
  return { left, right };
}

/** The left channel (every patch is centred unless a test pans one, so the right is equal). */
function renderQuanta(synth: Player, count: number): Float32Array {
  return renderStereo(synth, count).left;
}

describe.skipIf(!built)("SynthEngine over the real WASM module", () => {
  const sampleRate = 8000;

  function engine(): Player {
    return new Player(new SynthEngine(compiled(), sampleRate), sampleRate);
  }

  it("needs no imports, because an AudioWorklet cannot provide any", () => {
    expect(WebAssembly.Module.imports(compiled())).toEqual([]);
  });

  it("speaks the ABI version the page expects, and renders a centred note equally in both channels", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    expect(synth.schedule(note(1, 0, 1, 440), 0, 1)).toBe(true);
    const { left, right } = renderStereo(synth, 10);
    expect(peak(left)).toBeGreaterThan(0.01);
    expect([...left]).toEqual([...right]);
  });

  it("places a patch panned hard right only in the right channel", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    expect(synth.setParam(4, PARAM_PAN, 1)).toBe(true);
    synth.stop();
    expect(synth.schedule(note(1, 0, 1, 440, 4), 0, 1)).toBe(true);
    const { left, right } = renderStereo(synth, 10);
    expect(peak(left)).toBeLessThan(1e-6);
    expect(peak(right)).toBeGreaterThan(0.01);
    expect(synth.setParam(4, PARAM_PAN, 2)).toBe(false);
    expect(synth.setParam(16, PARAM_GAIN, 1)).toBe(false);
  });

  it("accepts every setting of the generated table at both ends of its range", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    for (const spec of PATCH_PARAMS) {
      expect(synth.setParam(1, spec.id, spec.min), spec.key).toBe(true);
      expect(synth.setParam(1, spec.id, spec.max), spec.key).toBe(true);
      expect(synth.setParam(1, spec.id, spec.max + 1), spec.key).toBe(false);
    }
  });

  it("draws a cycle of the wavetable: a sine at 0, something else at 3", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    const sine = synth.wavePreview(0, 128);
    expect(sine).toHaveLength(128);
    expect(sine[32]).toBeGreaterThan(0.9);
    const saw = synth.wavePreview(3, 128);
    expect([...saw]).not.toEqual([...sine]);
  });

  it("draws each wave family from its own frames, built the first time it is asked for", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    const classic = synth.wavePreview(1.5, 128, 0.5, 0);
    for (const family of [1, 2, 3]) {
      const drawn = synth.wavePreview(1.5, 128, 0.5, family);
      expect(drawn, `family ${String(family)}`).toHaveLength(128);
      expect([...drawn], `family ${String(family)}`).not.toEqual([...classic]);
      expect(drawn.every(Number.isFinite)).toBe(true);
      expect(Math.max(...drawn.map(Math.abs))).toBeLessThanOrEqual(1.0001);
    }
  });

  it("draws the filter's response: flat when off, falling above a low-pass's cutoff, refused out of range", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    const off = synth.filterResponse({ mode: 0, cutoffHz: 1000, resonance: 0 }, 64);
    expect(off).toHaveLength(64);
    expect(off.every(db => db === 0)).toBe(true);
    const lowPass = synth.filterResponse({ mode: 1, cutoffHz: 1000, resonance: 0 }, 64);
    expect(lowPass[0]).toBeCloseTo(0, 1);
    expect(lowPass[63]).toBeLessThan(-40);
    // Higher resonance lifts the response near the cutoff.
    const resonant = synth.filterResponse({ mode: 1, cutoffHz: 1000, resonance: 0.9 }, 64);
    expect(Math.max(...resonant)).toBeGreaterThan(Math.max(...lowPass) + 6);
    expect(synth.filterResponse({ mode: 1, cutoffHz: 5, resonance: 0 }, 64)).toHaveLength(0);
    expect(synth.filterResponse({ mode: 1.5, cutoffHz: 1000, resonance: 0 }, 64)).toHaveLength(0);
  });

  it("switches the summation kernel over render calls, and a preview then shows it", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    expect(synth.kernel()).toBe(0);
    const square = synth.wavePreview(2, 240);
    expect(synth.setKernel(KERNELS.length)).toBe(false);
    expect(synth.setKernel(1)).toBe(true);
    // Not at once: the tables are built over the next render calls.
    expect(synth.kernel()).toBe(0);
    expect(synth.settleKernel(1)).toBe(true);
    expect(synth.kernel()).toBe(1);
    const tapered = synth.wavePreview(2, 240);
    expect([...tapered]).not.toEqual([...square]);
    // The plain sum rings above the ideal square's height; Fejér's positive kernel does not.
    expect(peak(square)).toBeGreaterThan(peak(tapered));
  });

  it("a changed wavetable position changes the sound of a held note", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    expect(synth.schedule(note(1, 0, 2, 220), 0, 2)).toBe(true);
    renderStereo(synth, 10);
    const before = renderStereo(synth, 4).left;
    expect(synth.setParam(0, param("morph"), 3)).toBe(true);
    renderStereo(synth, 10);
    const after = renderStereo(synth, 4).left;
    expect([...after]).not.toEqual([...before]);
  });

  it("is silent before a note starts and sounds after it, at the scheduled time", () => {
    const synth = engine();
    synth.play([note(1, 0.25, 1, 440)], 0);
    expect(synth.refused).toBe(0);
    // 0.25 s at 8 kHz is frame 2000, which is quantum 15.6: the first 15 quanta are silent.
    expect(peak(renderQuanta(synth, 15))).toBe(0);
    expect(peak(renderQuanta(synth, 10))).toBeGreaterThan(0.01);
  });

  it("starts at the offset: earlier notes are dropped and a sounding one starts at once", () => {
    const synth = engine();
    synth.play([note(1, 0, 1, 440), note(2, 0.5, 3, 660), note(3, 4, 5, 880)], 2);
    expect(synth.refused).toBe(0);
    // Note 2 is already sounding at offset 2, so the first quantum is not silent.
    expect(peak(renderQuanta(synth, 2))).toBeGreaterThan(0.01);
  });

  it("plays a piece far longer than the synth’s queue, because it schedules a window at a time", () => {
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

  it("stops at once", () => {
    const synth = engine();
    synth.play([note(1, 0, 10, 440)], 0);
    renderQuanta(synth, 4);
    synth.stop();
    expect(peak(renderQuanta(synth, 1))).toBe(0);
  });

  it("keeps unisons as two notes and stays in range", () => {
    const synth = engine();
    synth.play([note(1, 0, 1, 440), note(2, 0, 1, 440)], 0);
    const samples = renderQuanta(synth, 20);
    expect(peak(samples)).toBeGreaterThan(0.01);
    expect(peak(samples)).toBeLessThanOrEqual(1);
  });

  it("refuses a note it cannot schedule instead of throwing", () => {
    const synth = new SynthEngine(compiled(), sampleRate);
    expect(synth.schedule(note(1, 0, 1, 440), Number.NaN, 1)).toBe(false);
    expect(synth.schedule(note(1, 0, 1, 440), 0, 1)).toBe(true);
  });

  it("throws when constructed with an invalid sample rate", () => {
    const mod = compiled();
    expect(() => new SynthEngine(mod, 0)).toThrow("sampleRate");
    expect(() => new SynthEngine(mod, Number.NaN)).toThrow("sampleRate");
    expect(() => new SynthEngine(mod, 1e12)).toThrow("sampleRate");
  });
});
