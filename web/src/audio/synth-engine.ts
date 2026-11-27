// The WASM synth behind its C ABI (crates/mt-synth-wasm). Plain TypeScript with no browser API, so
// the worklet uses it and Node tests can run the real module.

import { PREVIEW_MAX, SYNTH_ABI_VERSION } from '../generated/synth_params';
import type { PlaybackView } from '../generated/wire';

/** What `mt-synth-wasm` exports. The names and the status codes are part of its ABI. */
interface SynthExports {
  readonly memory: WebAssembly.Memory;
  synth_abi_version(): number;
  synth_new(sampleRate: number): number;
  synth_schedule(
    handle: number,
    key: number,
    startSeconds: number,
    endSeconds: number,
    frequencyHz: number,
    velocity: number,
    patch: number,
  ): number;
  synth_set_param(handle: number, patch: number, param: number, value: number): number;
  synth_set_reverb(handle: number, param: number, value: number): number;
  synth_set_kernel(handle: number, kernel: number): number;
  synth_kernel(handle: number): number;
  synth_wave_preview(handle: number, morph: number, samples: number): number;
  synth_clear(handle: number): void;
  synth_render(handle: number, frames: number): number;
}

/** `Status::Ok` of the C ABI. */
const STATUS_OK = 0;

/** The frames per render quantum: the largest block `synth_render` accepts. */
export const RENDER_QUANTUM = 128;

const EXPORTS = [
  'memory',
  'synth_abi_version',
  'synth_new',
  'synth_schedule',
  'synth_set_param',
  'synth_set_reverb',
  'synth_set_kernel',
  'synth_kernel',
  'synth_wave_preview',
  'synth_clear',
  'synth_render',
];

function isSynthExports(candidate: object): candidate is SynthExports {
  return EXPORTS.every((name) => name in candidate);
}

export class SynthEngine {
  private readonly exports: SynthExports;
  private readonly handle: number;
  private view: Float32Array;

  /**
   * Instantiates synchronously, which is the only way inside an AudioWorklet constructor. Refuses
   * a module built for another version of the ABI, rather than misreading it.
   */
  constructor(module: WebAssembly.Module, sampleRate: number) {
    const instance = new WebAssembly.Instance(module, {});
    if (!isSynthExports(instance.exports)) {
      throw new Error(
        'the WASM module does not export the synth ABI (rebuild it: cargo xtask wasm)',
      );
    }
    const version = instance.exports.synth_abi_version();
    if (version !== SYNTH_ABI_VERSION) {
      throw new Error(
        `the WASM synth speaks ABI ${String(version)}, the page ${String(SYNTH_ABI_VERSION)}: rebuild both`,
      );
    }
    this.exports = instance.exports;
    this.handle = this.exports.synth_new(sampleRate);
    this.view = new Float32Array(this.exports.memory.buffer);
  }

  /**
   * Schedules a note, with its patch, to start and end `startSeconds` and `endSeconds` from the
   * next sample to be rendered. Returns false if the synth refused it (a full queue or a bad
   * argument).
   */
  schedule(note: PlaybackView, startSeconds: number, endSeconds: number): boolean {
    const status = this.exports.synth_schedule(
      this.handle,
      note.key,
      startSeconds,
      endSeconds,
      note.frequency_hz,
      note.velocity,
      note.patch,
    );
    return status === STATUS_OK;
  }

  /** Sets one parameter of one patch. Returns false if refused (unknown, or out of range). */
  setParam(patch: number, param: number, value: number): boolean {
    return this.exports.synth_set_param(this.handle, patch, param, value) === STATUS_OK;
  }

  /** Sets one reverb setting (`REVERB_PARAMS`). Returns false if refused. */
  setReverb(param: number, value: number): boolean {
    return this.exports.synth_set_reverb(this.handle, param, value) === STATUS_OK;
  }

  /**
   * Asks for a summation kernel (`KERNELS`). The synth builds its tables over the next render
   * calls and crossfades to them, so the sound changes after about a second; `kernel()` reports
   * the switch when it is done. Returns false if refused (an unknown number).
   */
  setKernel(kernel: number): boolean {
    return this.exports.synth_set_kernel(this.handle, kernel) === STATUS_OK;
  }

  /** The number of the kernel that is sounding now. */
  kernel(): number {
    return this.exports.synth_kernel(this.handle);
  }

  /**
   * Asks for a kernel and renders silent quanta until it is in use, so a waveform preview drawn
   * next shows it. Nothing sounds on an engine nobody plays, so this is only a way to run the
   * build. Gives up after `limit` quanta; returns whether the kernel is in use.
   */
  settleKernel(kernel: number, limit = 2000): boolean {
    if (!this.setKernel(kernel)) {
      return false;
    }
    const silence = new Float32Array(RENDER_QUANTUM);
    for (let quanta = 0; quanta < limit && this.kernel() !== kernel; quanta += 1) {
      this.render(silence, new Float32Array(RENDER_QUANTUM));
    }
    return this.kernel() === kernel;
  }

  /**
   * One cycle of the wavetable at `morph` (0 sine to 3 saw), as `samples` values, drawn by the
   * synth itself so the page needs no knowledge of the shapes. Empty if refused.
   */
  wavePreview(morph: number, samples: number): Float32Array {
    const count = Math.min(Math.max(0, Math.floor(samples)), PREVIEW_MAX);
    const pointer = this.exports.synth_wave_preview(this.handle, morph, count);
    if (pointer === 0) {
      return new Float32Array(0);
    }
    if (this.view.buffer !== this.exports.memory.buffer) {
      this.view = new Float32Array(this.exports.memory.buffer);
    }
    const first = pointer / Float32Array.BYTES_PER_ELEMENT;
    return this.view.slice(first, first + count);
  }

  /** Stops every voice at once. */
  stop(): void {
    this.exports.synth_clear(this.handle);
  }

  /**
   * Renders into `left` and `right`, at most one quantum. The WASM memory never grows after
   * `synth_new`, but the view is re-created if it ever does, because a growth detaches the old one.
   */
  render(left: Float32Array, right: Float32Array): void {
    const frames = Math.min(left.length, right.length, RENDER_QUANTUM);
    const pointer = this.exports.synth_render(this.handle, frames);
    if (pointer === 0) {
      return;
    }
    if (this.view.buffer !== this.exports.memory.buffer) {
      this.view = new Float32Array(this.exports.memory.buffer);
    }
    // The pointer is a byte address of f32 samples, which are 4-byte aligned. The buffer is
    // planar: the right channel starts one quantum after the left.
    const first = pointer / Float32Array.BYTES_PER_ELEMENT;
    left.set(this.view.subarray(first, first + frames));
    right.set(this.view.subarray(first + RENDER_QUANTUM, first + RENDER_QUANTUM + frames));
  }
}
