// The AudioWorklet processor: it owns a Player over a SynthEngine and fills each output block from
// it, handing the synth a window of notes ahead as it goes. Table generation happens in the
// constructor, never in `process()`.

import { Player } from "./player.ts";
import { SynthEngine } from "./synth-engine.ts";
import { type FromWorklet, type SynthProcessorOptions, type ToWorklet } from "./synth-worklet.types.ts";

// The Web Audio worklet scope is not in TypeScript's DOM library, so what is used is declared.
declare class AudioWorkletProcessor {
  public readonly port: MessagePort;
  constructor(options?: unknown);
}
declare function registerProcessor(name: string, processor: new (options: never) => unknown): void;
declare const currentTime: number;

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
    this.port.addEventListener("message", (event: MessageEvent<ToWorklet>): void => {
      this.handle(event.data);
    });
    this.port.start();
  }

  private handle(message: ToWorklet): void {
    if (message.type === "param") {
      // Between render quanta; the synth smooths the change, so it never clicks.
      this.engine.setParam(message.patch, message.param, message.value);
      return;
    }
    if (message.type === "reverb") {
      this.engine.setReverb(message.param, message.value);
      return;
    }
    if (message.type === "effect") {
      this.engine.setEffect(message.param, message.value);
      return;
    }
    if (message.type === "kernel") {
      // The synth builds the tables a few rows per render call and crossfades; nothing here waits.
      this.engine.setKernel(message.kernel);
      return;
    }
    if (message.type === "play") {
      this.player.play(message.notes, message.offsetSeconds, message.tempos);
      this.reported = 0;
      // Messages run between render quanta, so `currentTime` is when the first note's time zero
      // is rendered: the exact moment the playhead starts.
      const reply: FromWorklet = { type: "started", contextTime: currentTime };
      this.port.postMessage(reply);
    } else {
      this.player.stop();
      const reply: FromWorklet = { type: "stopped" };
      this.port.postMessage(reply);
    }
    this.reportRefused();
  }

  private reportRefused(): void {
    if (this.player.refused > this.reported) {
      this.reported = this.player.refused;
      const report: FromWorklet = { type: "refused", count: this.reported };
      this.port.postMessage(report);
    }
  }

  private reportKernel(): void {
    const active = this.engine.kernel();
    if (active !== this.reportedKernel) {
      this.reportedKernel = active;
      const report: FromWorklet = { type: "kernel", active };
      this.port.postMessage(report);
    }
  }

  public process(_inputs: Float32Array[][], outputs: Float32Array[][]): boolean {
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

registerProcessor("bandtable", SynthProcessor);
