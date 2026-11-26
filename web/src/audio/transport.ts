// The transport: an AudioContext, the compiled WASM module, the worklet node, and the playhead.
// The browser needs a user gesture before audio may start, so everything is created on the
// first call to `play`.

import type { PlaybackView } from '../generated/wire';
import workletUrl from './synth-worklet.ts?worker&url';
import type { FromWorklet, SynthProcessorOptions, ToWorklet } from './synth-worklet';

const WASM_URL = '/mt_synth.wasm';

interface Running {
  readonly context: AudioContext;
  readonly node: AudioWorkletNode;
}

export class Transport {
  private running: Running | undefined;
  /** The context time at which score time `offset` is heard, while playing. */
  private startedAt: number | undefined;
  private offset = 0;
  private requested = false;

  /** Whether playing has been asked for and not stopped (the first notes may still be loading). */
  get playing(): boolean {
    return this.requested;
  }

  /**
   * The playhead in seconds of score time. While stopped it is where playback will start. The
   * output latency is subtracted so the playhead matches what is heard, not what is rendered.
   */
  position(): number {
    if (this.running === undefined || this.startedAt === undefined) {
      return this.offset;
    }
    const { context } = this.running;
    const latency = context.outputLatency || context.baseLatency;
    return Math.max(this.offset, this.offset + context.currentTime - this.startedAt - latency);
  }

  /** Moves the start point of the next `play` (and the playhead while stopped). */
  seek(seconds: number): void {
    if (!this.playing) {
      this.offset = Math.max(0, seconds);
    }
  }

  /** Starts playing `notes` from the current start point. */
  async play(notes: readonly PlaybackView[]): Promise<void> {
    this.requested = true;
    const { node } = await this.ensureRunning();
    if (!this.playing) {
      return; // stopped while the audio was loading
    }
    const message: ToWorklet = { type: 'play', notes, offsetSeconds: this.offset };
    node.port.postMessage(message);
  }

  /** Stops at once and keeps the playhead where it was, so `play` resumes from there. */
  stop(): void {
    this.offset = this.position();
    this.requested = false;
    this.startedAt = undefined;
    if (this.running !== undefined) {
      const message: ToWorklet = { type: 'stop' };
      this.running.node.port.postMessage(message);
    }
  }

  /** Goes back to the start and stops. */
  rewind(): void {
    this.stop();
    this.offset = 0;
  }

  private async ensureRunning(): Promise<Running> {
    if (this.running !== undefined) {
      await this.running.context.resume();
      return this.running;
    }
    const context = new AudioContext();
    const response = await fetch(WASM_URL);
    if (!response.ok) {
      throw new Error(`cannot load ${WASM_URL}: HTTP ${String(response.status)}`);
    }
    const module = await WebAssembly.compile(await response.arrayBuffer());
    await context.audioWorklet.addModule(workletUrl);
    const processorOptions: SynthProcessorOptions = { module, sampleRate: context.sampleRate };
    const node = new AudioWorkletNode(context, 'mt-synth', {
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [1],
      processorOptions,
    });
    node.port.onmessage = (event: MessageEvent<FromWorklet>): void => {
      if (event.data.type === 'started' && this.requested) {
        this.startedAt = event.data.contextTime;
      }
    };
    node.connect(context.destination);
    this.running = { context, node };
    await context.resume();
    return this.running;
  }
}
