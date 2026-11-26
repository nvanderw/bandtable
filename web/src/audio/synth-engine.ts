// The WASM synth behind its C ABI (crates/mt-synth-wasm). Plain TypeScript with no browser API, so
// the worklet uses it and Node tests can run the real module.

import type { PlaybackView } from '../generated/wire';

/** What `mt-synth-wasm` exports. The names and the status codes are part of its ABI. */
interface SynthExports {
  readonly memory: WebAssembly.Memory;
  synth_new(sampleRate: number): number;
  synth_schedule(
    handle: number,
    key: number,
    startSeconds: number,
    endSeconds: number,
    frequencyHz: number,
    velocity: number,
  ): number;
  synth_clear(handle: number): void;
  synth_render(handle: number, frames: number): number;
}

/** `Status::Ok` of the C ABI. */
const STATUS_OK = 0;

/** The frames per render quantum: the largest block `synth_render` accepts. */
export const RENDER_QUANTUM = 128;

function isSynthExports(candidate: object): candidate is SynthExports {
  return (
    'memory' in candidate &&
    'synth_new' in candidate &&
    'synth_schedule' in candidate &&
    'synth_clear' in candidate &&
    'synth_render' in candidate
  );
}

export class SynthEngine {
  private readonly exports: SynthExports;
  private readonly handle: number;
  private view: Float32Array;

  /** Instantiates synchronously, which is the only way inside an AudioWorklet constructor. */
  constructor(module: WebAssembly.Module, sampleRate: number) {
    const instance = new WebAssembly.Instance(module, {});
    if (!isSynthExports(instance.exports)) {
      throw new Error('the WASM module does not export the synth ABI');
    }
    this.exports = instance.exports;
    this.handle = this.exports.synth_new(sampleRate);
    this.view = new Float32Array(this.exports.memory.buffer);
  }

  /**
   * Stops everything and schedules `notes` as if the piece started at `offsetSeconds`: notes that
   * ended before it are dropped, and a note that is already sounding starts at once.
   * Returns how many notes were refused (a full queue or a bad argument).
   */
  play(notes: readonly PlaybackView[], offsetSeconds: number): number {
    this.exports.synth_clear(this.handle);
    let refused = 0;
    for (const note of notes) {
      if (note.end_seconds <= offsetSeconds) {
        continue;
      }
      const status = this.exports.synth_schedule(
        this.handle,
        note.key,
        Math.max(0, note.start_seconds - offsetSeconds),
        note.end_seconds - offsetSeconds,
        note.frequency_hz,
        note.velocity,
      );
      if (status !== STATUS_OK) {
        refused += 1;
      }
    }
    return refused;
  }

  /** Stops every voice at once. */
  stop(): void {
    this.exports.synth_clear(this.handle);
  }

  /**
   * Renders into `output`, at most one quantum. The WASM memory never grows after `synth_new`, but
   * the view is re-created if it ever does, because a growth detaches the old one.
   */
  render(output: Float32Array): void {
    const frames = Math.min(output.length, RENDER_QUANTUM);
    const pointer = this.exports.synth_render(this.handle, frames);
    if (pointer === 0) {
      return;
    }
    if (this.view.buffer !== this.exports.memory.buffer) {
      this.view = new Float32Array(this.exports.memory.buffer);
    }
    // The pointer is a byte address of f32 samples, which are 4-byte aligned.
    const first = pointer / Float32Array.BYTES_PER_ELEMENT;
    output.set(this.view.subarray(first, first + frames));
  }
}
