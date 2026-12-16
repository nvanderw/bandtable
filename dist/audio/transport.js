// The transport: an AudioContext, the compiled WASM module, the worklet node and the playhead. The
// browser needs a user gesture before audio may start, so everything is created on the first call
// to `play`.
//
// It ends at the worklet node's stereo output. What follows (a volume, meters, the destination) is
// the caller's, connected once by `TransportOptions.connect` when the audio starts. Where the WASM
// module and the built worklet file are served is the caller's too, so no bundler is assumed.
import {} from "../generated/synth_params.js";
import { synthModule } from "./module.js";
import {} from "./synth-worklet.types.js";
function toDestination(output, context) {
    output.connect(context.destination);
}
export class Transport {
    options;
    running;
    starting;
    /** Monotonic generation incremented on play/stop/finish so superseded cold starts do not fire. */
    playGeneration = 0;
    /** The context time at which score time `offset` is heard, while playing. */
    startedAt;
    offset = 0;
    requested = false;
    notes = [];
    tempos = [];
    /** Every patch parameter set so far, by patch and parameter, so a new worklet gets them too. */
    params = new Map();
    /** Every reverb setting set so far, by number, likewise. */
    reverb = new Map();
    /** Every chorus and delay setting set so far, by number, likewise. */
    effects = new Map();
    /** The summation kernel asked for last (its number), sent again to a new worklet. */
    kernel;
    changes = 0;
    /** Called when the synth refuses notes, with how many so far in this playback. */
    onRefused = () => undefined;
    /** Called with the number of the summation kernel that is sounding, when it is known or changes. */
    onKernel = () => undefined;
    constructor(options) {
        this.options = options;
    }
    /** Whether playing has been asked for and not stopped (the first notes may still be loading). */
    get playing() {
        return this.requested;
    }
    /**
     * The playhead in seconds of score time. While stopped it is where playback will start. The
     * output latency is subtracted so the playhead matches what is heard, not what is rendered.
     */
    position() {
        if (this.running === undefined || this.startedAt === undefined) {
            return this.offset;
        }
        const { context } = this.running;
        const latency = context.outputLatency || context.baseLatency;
        return Math.max(this.offset, this.offset + context.currentTime - this.startedAt - latency);
    }
    /** Moves the playhead. While playing, playback jumps there and carries on. */
    seek(seconds) {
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
    replace(notes, tempos, seconds) {
        this.notes = notes;
        this.tempos = tempos;
        if (this.playing) {
            this.seek(seconds);
        }
        else {
            this.offset = Math.max(0, seconds);
        }
    }
    /** Starts playing `notes` from the current start point. */
    async play(notes, tempos) {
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
    postPlay() {
        this.post({ type: "play", notes: this.notes, tempos: this.tempos, offsetSeconds: this.offset });
    }
    /** Stops at once and keeps the playhead where it was, so `play` resumes from there. */
    stop() {
        this.playGeneration += 1;
        this.offset = this.position();
        this.requested = false;
        this.startedAt = undefined;
        this.post({ type: "stop" });
    }
    /** Goes back to the start and stops. */
    rewind() {
        this.stop();
        this.offset = 0;
    }
    /**
     * The piece has ended: back to the start, but the synth is not cleared, so the last notes'
     * release (and any reverb) rings out instead of being cut.
     */
    finish() {
        this.playGeneration += 1;
        this.requested = false;
        this.startedAt = undefined;
        this.offset = 0;
    }
    /**
     * Sets one parameter of one synth patch (`synth_set_param`). Kept, and sent again if the audio
     * starts later, so the synth always has every setting.
     */
    setParam(patch, param, value) {
        this.params.set(`${String(patch)}:${String(param)}`, { patch, param, value });
        this.changes += 1;
        this.post({ type: "param", patch, param, value });
    }
    /** Sets one reverb setting (`synth_set_reverb`), kept and sent again to a new worklet. */
    setReverb(param, value) {
        this.reverb.set(param, value);
        this.changes += 1;
        this.post({ type: "reverb", param, value });
    }
    /** Sets one chorus or delay setting (`synth_set_effect`), kept and sent again to a new worklet. */
    setEffect(param, value) {
        this.effects.set(param, value);
        this.changes += 1;
        this.post({ type: "effect", param, value });
    }
    /** Asks for a summation kernel (`synth_set_kernel`), kept and sent again to a new worklet. */
    setKernel(kernel) {
        this.kernel = kernel;
        this.changes += 1;
        this.post({ type: "kernel", kernel });
    }
    /**
     * How many settings have been sent to the synth. It changes whenever the sound does, so
     * anything made from `settings()` can be refreshed exactly when it has to be.
     */
    get settingsVersion() {
        return this.changes;
    }
    /** A copy of every setting sent to the synth so far: everything that makes the sound but the notes. */
    settings() {
        return {
            kernel: this.kernel,
            reverb: new Map(this.reverb),
            effects: new Map(this.effects),
            params: [...this.params.values()],
        };
    }
    post(message) {
        this.running?.node.port.postMessage(message);
    }
    async ensureRunning() {
        if (this.running !== undefined) {
            await this.running.context.resume();
            return this.running;
        }
        this.starting ??= this.startAudio().catch((error) => {
            this.starting = undefined;
            throw error;
        });
        const running = await this.starting;
        await running.context.resume();
        return running;
    }
    async startAudio() {
        const context = new AudioContext();
        const module = await synthModule(this.options.moduleUrl);
        await context.audioWorklet.addModule(this.options.workletUrl);
        const processorOptions = { module, sampleRate: context.sampleRate };
        const node = new AudioWorkletNode(context, "bandtable", {
            numberOfInputs: 0,
            numberOfOutputs: 1,
            outputChannelCount: [2],
            processorOptions,
        });
        node.port.addEventListener("message", (event) => {
            this.receive(event.data);
        });
        node.port.start();
        (this.options.connect ?? toDestination)(node, context);
        this.running = { context, node };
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
    receive(message) {
        if (message.type === "started" && this.requested) {
            this.startedAt = message.contextTime;
        }
        else if (message.type === "kernel") {
            this.onKernel(message.active);
        }
        else if (message.type === "refused") {
            this.onRefused(message.count);
        }
    }
}
