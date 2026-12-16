// The transport: an AudioContext, the compiled WASM module, the worklet node, the volume, the level
// meter's analysers, and the playhead. The browser needs a user gesture before audio may start, so
// everything is created on the first call to `play`.
//
// The graph is worklet (stereo) → gain (volume) → destination, and after the gain a splitter feeds
// one analyser per channel, so the meter shows what is heard on each side.

import { type SynthNote, type TempoChange } from "../generated/synth_params.ts";
import { type SoundState } from "../sound/state.ts";
import { volumeGain } from "./level.ts";
import { synthModule } from "./module.ts";
// oxlint-disable-next-line import/default -- Vite virtual ?worker&url export
import workletUrl from "./synth-worklet.ts?worker&url";
import { type FromWorklet, type SynthProcessorOptions, type ToWorklet } from "./synth-worklet.types.ts";

interface Running {
  readonly context: AudioContext;
  readonly node: AudioWorkletNode;
  readonly gain: GainNode;
  readonly analysers: readonly [AnalyserNode, AnalyserNode];
  readonly samples: Float32Array<ArrayBuffer>;
}

/** The RMS level of what an analyser last saw. */
function rms(analyser: AnalyserNode, samples: Float32Array<ArrayBuffer>): number {
  analyser.getFloatTimeDomainData(samples);
  let sum = 0;
  for (const sample of samples) {
    sum += sample * sample;
  }
  return Math.sqrt(sum / samples.length);
}

export class Transport {
  private running: Running | undefined;
  private starting: Promise<Running> | undefined;
  /** Monotonic generation incremented on play/stop/finish so superseded cold starts do not fire. */
  private playGeneration = 0;
  /** The context time at which score time `offset` is heard, while playing. */
  private startedAt: number | undefined;
  private offset = 0;
  private requested = false;
  private notes: readonly SynthNote[] = [];
  private tempos: readonly TempoChange[] = [];
  private volume = 0.8;
  /** Every patch parameter set so far, by patch and parameter, so a new worklet gets them too. */
  private readonly params = new Map<string, { patch: number; param: number; value: number }>();
  /** Every reverb setting set so far, by number, likewise. */
  private readonly reverb = new Map<number, number>();
  /** Every chorus and delay setting set so far, by number, likewise. */
  private readonly effects = new Map<number, number>();
  /** The summation kernel asked for last (its number), sent again to a new worklet. */
  private kernel: number | undefined;
  private changes = 0;

  /** Called when the synth refuses notes, with how many so far in this playback. */
  public onRefused: (count: number) => void = () => undefined;
  /** Called with the number of the summation kernel that is sounding, when it is known or changes. */
  public onKernel: (active: number) => void = () => undefined;

  /** Whether playing has been asked for and not stopped (the first notes may still be loading). */
  public get playing(): boolean {
    return this.requested;
  }

  /**
   * The playhead in seconds of score time. While stopped it is where playback will start. The
   * output latency is subtracted so the playhead matches what is heard, not what is rendered.
   */
  public position(): number {
    if (this.running === undefined || this.startedAt === undefined) {
      return this.offset;
    }
    const { context } = this.running;
    const latency = context.outputLatency || context.baseLatency;
    return Math.max(this.offset, this.offset + context.currentTime - this.startedAt - latency);
  }

  /** Moves the playhead. While playing, playback jumps there and carries on. */
  public seek(seconds: number): void {
    this.offset = Math.max(0, seconds);
    if (this.playing && this.running !== undefined) {
      this.startedAt = undefined;
      this.postPlay();
    }
  }

  /**
   * Swaps in a new performance of the same piece (another tempo) with the playhead at `seconds`
   * of it. While playing, playback carries on from there with the new notes.
   */
  public replace(notes: readonly SynthNote[], tempos: readonly TempoChange[], seconds: number): void {
    this.notes = notes;
    this.tempos = tempos;
    if (this.playing) {
      this.seek(seconds);
    } else {
      this.offset = Math.max(0, seconds);
    }
  }

  /** Starts playing `notes` from the current start point. */
  public async play(notes: readonly SynthNote[], tempos: readonly TempoChange[]): Promise<void> {
    this.playGeneration += 1;
    const generation = this.playGeneration;
    this.requested = true;
    this.notes = notes;
    this.tempos = tempos;
    await this.ensureRunning();
    if (!this.playing || generation !== this.playGeneration) {
      return; // stopped or superseded while the audio was loading
    }
    this.postPlay();
  }

  private postPlay(): void {
    this.post({ type: "play", notes: this.notes, tempos: this.tempos, offsetSeconds: this.offset });
  }

  /** Stops at once and keeps the playhead where it was, so `play` resumes from there. */
  public stop(): void {
    this.playGeneration += 1;
    this.offset = this.position();
    this.requested = false;
    this.startedAt = undefined;
    this.post({ type: "stop" });
  }

  /** Goes back to the start and stops. */
  public rewind(): void {
    this.stop();
    this.offset = 0;
  }

  /**
   * The piece has ended: back to the start, but the synth is not cleared, so the last notes'
   * release (and any reverb) rings out instead of being cut.
   */
  public finish(): void {
    this.playGeneration += 1;
    this.requested = false;
    this.startedAt = undefined;
    this.offset = 0;
  }

  /** Sets the volume, 0 to 1. Kept for the next start if the audio is not running yet. */
  public setVolume(volume: number): void {
    this.volume = volume;
    if (this.running !== undefined) {
      this.running.gain.gain.setTargetAtTime(volumeGain(volume), this.running.context.currentTime, 0.01);
    }
  }

  /**
   * The RMS level of what is heard on each side, left and right, over the analysers' last
   * window; 0 before audio starts.
   */
  public levels(): [number, number] {
    if (this.running === undefined) {
      return [0, 0];
    }
    const { analysers, samples } = this.running;
    return [rms(analysers[0], samples), rms(analysers[1], samples)];
  }

  /**
   * Sets one parameter of one synth patch (`synth_set_param`). Kept, and sent again if the audio
   * starts later, so the synth always has every setting.
   */
  public setParam(patch: number, param: number, value: number): void {
    this.params.set(`${String(patch)}:${String(param)}`, { patch, param, value });
    this.changes += 1;
    this.post({ type: "param", patch, param, value });
  }

  /** Sets one reverb setting (`synth_set_reverb`), kept and sent again to a new worklet. */
  public setReverb(param: number, value: number): void {
    this.reverb.set(param, value);
    this.changes += 1;
    this.post({ type: "reverb", param, value });
  }

  /** Sets one chorus or delay setting (`synth_set_effect`), kept and sent again to a new worklet. */
  public setEffect(param: number, value: number): void {
    this.effects.set(param, value);
    this.changes += 1;
    this.post({ type: "effect", param, value });
  }

  /** Asks for a summation kernel (`synth_set_kernel`), kept and sent again to a new worklet. */
  public setKernel(kernel: number): void {
    this.kernel = kernel;
    this.changes += 1;
    this.post({ type: "kernel", kernel });
  }

  /**
   * How many settings have been sent to the synth. It changes whenever the sound does, so a
   * download link made from `sound()` can be refreshed exactly when it has to be.
   */
  public get settingsVersion(): number {
    return this.changes;
  }

  /**
   * Everything sent to the synth that makes the sound, for the download (`sound/state.ts`).
   * `startingPans` is the pan a server starts each patch's voice at.
   */
  public sound(startingPans: ReadonlyMap<number, number>): SoundState {
    return {
      kernel: this.kernel,
      reverb: this.reverb,
      effects: this.effects,
      params: this.params.values(),
      startingPans,
    };
  }

  private post(message: ToWorklet): void {
    this.running?.node.port.postMessage(message);
  }

  private async ensureRunning(): Promise<Running> {
    if (this.running !== undefined) {
      await this.running.context.resume();
      return this.running;
    }
    this.starting ??= this.startAudio().catch((error: unknown) => {
      this.starting = undefined;
      throw error;
    });
    const running = await this.starting;
    await running.context.resume();
    return running;
  }

  private async startAudio(): Promise<Running> {
    const context = new AudioContext();
    const module = await synthModule();
    await context.audioWorklet.addModule(workletUrl);
    const processorOptions: SynthProcessorOptions = { module, sampleRate: context.sampleRate };
    const node = new AudioWorkletNode(context, "mt-synth", {
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [2],
      processorOptions,
    });
    node.port.addEventListener("message", (event: MessageEvent<FromWorklet>): void => {
      this.receive(event.data);
    });
    node.port.start();
    const gain = new GainNode(context, { gain: volumeGain(this.volume) });
    node.connect(gain).connect(context.destination);
    const splitter = new ChannelSplitterNode(context, { numberOfOutputs: 2 });
    gain.connect(splitter);
    const analysers: [AnalyserNode, AnalyserNode] = [
      new AnalyserNode(context, { fftSize: 2048 }),
      new AnalyserNode(context, { fftSize: 2048 }),
    ];
    splitter.connect(analysers[0], 0);
    splitter.connect(analysers[1], 1);
    const samples = new Float32Array(analysers[0].fftSize);
    this.running = { context, node, gain, analysers, samples };
    for (const setting of this.params.values()) {
      this.post({ type: "param", ...setting });
    }
    for (const [param, value] of this.reverb) {
      this.post({ type: "reverb", param, value });
    }
    for (const [param, value] of this.effects) {
      this.post({ type: "effect", param, value });
    }
    if (this.kernel !== undefined) {
      this.post({ type: "kernel", kernel: this.kernel });
    }
    return this.running;
  }

  private receive(message: FromWorklet): void {
    if (message.type === "started" && this.requested) {
      this.startedAt = message.contextTime;
    } else if (message.type === "kernel") {
      this.onKernel(message.active);
    } else if (message.type === "refused") {
      this.onRefused(message.count);
    }
  }
}
