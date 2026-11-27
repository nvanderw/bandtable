// The AudioWorklet processor: it owns a Player over a SynthEngine and fills each output block from
// it, handing the synth a window of notes ahead as it goes. Table generation happens in the
// constructor, never in `process()`.

import type { PlaybackView } from '../generated/wire';
import { Player } from './player';
import { SynthEngine } from './synth-engine';

// The Web Audio worklet scope is not in TypeScript's DOM library, so what is used is declared.
declare class AudioWorkletProcessor {
  readonly port: MessagePort;
  constructor(options?: unknown);
}
declare function registerProcessor(name: string, processor: new (options: never) => unknown): void;
declare const currentTime: number;

/** What the main thread passes in `processorOptions`. */
export interface SynthProcessorOptions {
  readonly module: WebAssembly.Module;
  readonly sampleRate: number;
}

/** Messages from the main thread. */
export type ToWorklet =
  | {
      readonly type: 'play';
      readonly notes: readonly PlaybackView[];
      readonly offsetSeconds: number;
    }
  | { readonly type: 'stop' }
  /** Sets one parameter of one patch (`synth_set_param`). */
  | {
      readonly type: 'param';
      readonly patch: number;
      readonly param: number;
      readonly value: number;
    }
  /** Sets one reverb setting (`synth_set_reverb`). */
  | { readonly type: 'reverb'; readonly param: number; readonly value: number }
  /** Asks for a summation kernel (`synth_set_kernel`). */
  | { readonly type: 'kernel'; readonly kernel: number };

/** Messages to the main thread. */
export type FromWorklet =
  | { readonly type: 'started'; readonly contextTime: number }
  | { readonly type: 'stopped' }
  /** The kernel that is sounding now, sent first and again whenever a switch is done. */
  | { readonly type: 'kernel'; readonly active: number }
  /** The synth refused notes in this playback: `count` so far. */
  | { readonly type: 'refused'; readonly count: number };

class SynthProcessor extends AudioWorkletProcessor {
  private readonly engine: SynthEngine;
  private readonly player: Player;
  /** The refused count last reported, so a report is sent only when it grows. */
  private reported = 0;
  /** The kernel last reported as sounding, so a report is sent only when it changes. */
  private reportedKernel: number | undefined;

  constructor(options: { readonly processorOptions: SynthProcessorOptions }) {
    super();
    const { module, sampleRate } = options.processorOptions;
    this.engine = new SynthEngine(module, sampleRate);
    this.player = new Player(this.engine, sampleRate);
    this.port.onmessage = (event: MessageEvent<ToWorklet>): void => {
      this.handle(event.data);
    };
  }

  private handle(message: ToWorklet): void {
    if (message.type === 'param') {
      // Between render quanta; the synth smooths the change, so it never clicks.
      this.engine.setParam(message.patch, message.param, message.value);
      return;
    }
    if (message.type === 'reverb') {
      this.engine.setReverb(message.param, message.value);
      return;
    }
    if (message.type === 'kernel') {
      // The synth builds the tables a few rows per render call and crossfades; nothing here waits.
      this.engine.setKernel(message.kernel);
      return;
    }
    if (message.type === 'play') {
      this.player.play(message.notes, message.offsetSeconds);
      this.reported = 0;
      // Messages run between render quanta, so `currentTime` is when the first note's time zero
      // is rendered: the exact moment the playhead starts.
      const reply: FromWorklet = { type: 'started', contextTime: currentTime };
      this.port.postMessage(reply);
    } else {
      this.player.stop();
      const reply: FromWorklet = { type: 'stopped' };
      this.port.postMessage(reply);
    }
    this.reportRefused();
  }

  private reportRefused(): void {
    if (this.player.refused > this.reported) {
      this.reported = this.player.refused;
      const report: FromWorklet = { type: 'refused', count: this.reported };
      this.port.postMessage(report);
    }
  }

  private reportKernel(): void {
    const active = this.engine.kernel();
    if (active !== this.reportedKernel) {
      this.reportedKernel = active;
      const report: FromWorklet = { type: 'kernel', active };
      this.port.postMessage(report);
    }
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const left = outputs[0]?.[0];
    const right = outputs[0]?.[1];
    if (left !== undefined && right !== undefined) {
      this.player.render(left, right);
      this.reportRefused();
      this.reportKernel();
    }
    return true;
  }
}

registerProcessor('mt-synth', SynthProcessor);
