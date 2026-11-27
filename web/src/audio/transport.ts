// The transport: an AudioContext, the compiled WASM module, the worklet node, the volume, the level
// meter's analyser, and the playhead. The browser needs a user gesture before audio may start, so
// everything is created on the first call to `play`.
//
// The graph is worklet → gain (volume) → destination, with an analyser after the gain, so the
// meter shows what is heard.

import type { PlaybackView } from '../generated/wire';
import { volumeGain } from './level';
import workletUrl from './synth-worklet.ts?worker&url';
import type { FromWorklet, SynthProcessorOptions, ToWorklet } from './synth-worklet';

const WASM_URL = '/mt_synth.wasm';

interface Running {
  readonly context: AudioContext;
  readonly node: AudioWorkletNode;
  readonly gain: GainNode;
  readonly analyser: AnalyserNode;
  readonly samples: Float32Array<ArrayBuffer>;
}

export class Transport {
  private running: Running | undefined;
  /** The context time at which score time `offset` is heard, while playing. */
  private startedAt: number | undefined;
  private offset = 0;
  private requested = false;
  private notes: readonly PlaybackView[] = [];
  private volume = 0.8;

  /** Called when the synth refuses notes, with how many so far in this playback. */
  onRefused: (count: number) => void = () => undefined;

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

  /** Moves the playhead. While playing, playback jumps there and carries on. */
  seek(seconds: number): void {
    this.offset = Math.max(0, seconds);
    if (this.playing && this.running !== undefined) {
      this.startedAt = undefined;
      this.post({ type: 'play', notes: this.notes, offsetSeconds: this.offset });
    }
  }

  /**
   * Swaps in a new performance of the same piece (another tempo) with the playhead at `seconds`
   * of it. While playing, playback carries on from there with the new notes.
   */
  replace(notes: readonly PlaybackView[], seconds: number): void {
    this.notes = notes;
    if (this.playing) {
      this.seek(seconds);
    } else {
      this.offset = Math.max(0, seconds);
    }
  }

  /** Starts playing `notes` from the current start point. */
  async play(notes: readonly PlaybackView[]): Promise<void> {
    this.requested = true;
    this.notes = notes;
    await this.ensureRunning();
    if (!this.playing) {
      return; // stopped while the audio was loading
    }
    this.post({ type: 'play', notes, offsetSeconds: this.offset });
  }

  /** Stops at once and keeps the playhead where it was, so `play` resumes from there. */
  stop(): void {
    this.offset = this.position();
    this.requested = false;
    this.startedAt = undefined;
    this.post({ type: 'stop' });
  }

  /** Goes back to the start and stops. */
  rewind(): void {
    this.stop();
    this.offset = 0;
  }

  /**
   * The piece has ended: back to the start, but the synth is not cleared, so the last notes'
   * release (and any reverb) rings out instead of being cut.
   */
  finish(): void {
    this.requested = false;
    this.startedAt = undefined;
    this.offset = 0;
  }

  /** Sets the volume, 0 to 1. Kept for the next start if the audio is not running yet. */
  setVolume(volume: number): void {
    this.volume = volume;
    if (this.running !== undefined) {
      this.running.gain.gain.setTargetAtTime(
        volumeGain(volume),
        this.running.context.currentTime,
        0.01,
      );
    }
  }

  /** The RMS level of what is heard, over the analyser's last window; 0 before audio starts. */
  level(): number {
    if (this.running === undefined) {
      return 0;
    }
    const { analyser, samples } = this.running;
    analyser.getFloatTimeDomainData(samples);
    let sum = 0;
    for (const sample of samples) {
      sum += sample * sample;
    }
    return Math.sqrt(sum / samples.length);
  }

  private post(message: ToWorklet): void {
    this.running?.node.port.postMessage(message);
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
      this.receive(event.data);
    };
    const gain = new GainNode(context, { gain: volumeGain(this.volume) });
    const analyser = new AnalyserNode(context, { fftSize: 2048 });
    node.connect(gain).connect(context.destination);
    gain.connect(analyser);
    const samples = new Float32Array(analyser.fftSize);
    this.running = { context, node, gain, analyser, samples };
    await context.resume();
    return this.running;
  }

  private receive(message: FromWorklet): void {
    if (message.type === 'started' && this.requested) {
      this.startedAt = message.contextTime;
    } else if (message.type === 'refused') {
      this.onRefused(message.count);
    }
  }
}
