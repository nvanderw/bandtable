// The WASM synth behind its C ABI (crates/mt-synth-wasm). Plain TypeScript with no browser API, so
// the worklet uses it and Node tests can run the real module.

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
  synth_clear(handle: number): void;
  synth_render(handle: number, frames: number): number;
}

/** The ABI version this page speaks (`mt_synth_wasm::engine::ABI_VERSION`). */
export const ABI_VERSION = 2;

/** `Status::Ok` of the C ABI. */
const STATUS_OK = 0;

/** The frames per render quantum: the largest block `synth_render` accepts. */
export const RENDER_QUANTUM = 128;

/** `synth_set_param`'s parameter numbers (`mt_synth_wasm::engine::PARAM_*`). */
export const PARAM_GAIN = 0;
export const PARAM_PAN = 1;

const EXPORTS = [
  'memory',
  'synth_abi_version',
  'synth_new',
  'synth_schedule',
  'synth_set_param',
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
    if (version !== ABI_VERSION) {
      throw new Error(
        `the WASM synth speaks ABI ${String(version)}, the page ${String(ABI_VERSION)}: rebuild both`,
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
