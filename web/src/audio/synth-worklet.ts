// The AudioWorklet processor: it owns a SynthEngine and fills each output block from it. Table
// generation happens in the constructor, never in `process()`.

import type { PlaybackView } from '../generated/wire';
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
  | { readonly type: 'stop' };

/** Messages to the main thread. */
export type FromWorklet =
  | { readonly type: 'started'; readonly contextTime: number; readonly refused: number }
  | { readonly type: 'stopped' };

class SynthProcessor extends AudioWorkletProcessor {
  private readonly engine: SynthEngine;

  constructor(options: { readonly processorOptions: SynthProcessorOptions }) {
    super();
    const { module, sampleRate } = options.processorOptions;
    this.engine = new SynthEngine(module, sampleRate);
    this.port.onmessage = (event: MessageEvent<ToWorklet>): void => {
      this.handle(event.data);
    };
  }

  private handle(message: ToWorklet): void {
    if (message.type === 'play') {
      const refused = this.engine.play(message.notes, message.offsetSeconds);
      // Messages run between render quanta, so `currentTime` is when the first note's time zero
      // is rendered: the exact moment the playhead starts.
      const reply: FromWorklet = { type: 'started', contextTime: currentTime, refused };
      this.port.postMessage(reply);
    } else {
      this.engine.stop();
      const reply: FromWorklet = { type: 'stopped' };
      this.port.postMessage(reply);
    }
  }

  process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
    const channel = outputs[0]?.[0];
    if (channel !== undefined) {
      this.engine.render(channel);
    }
    return true;
  }
}

registerProcessor('mt-synth', SynthProcessor);
