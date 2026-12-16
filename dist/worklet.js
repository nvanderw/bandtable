// src/audio/schedule.ts
/**
* The notes of one playback, from `offset` on, handed out in start order as the window moves.
* A note that ended at or before the offset is never handed out; one that is still sounding at
* the offset is.
*/
var Schedule = class {
	notes;
	offset;
	next = 0;
	/** `notes` must be sorted by start, as the server sends them. */
	constructor(notes, offset) {
		this.notes = notes;
		this.offset = offset;
	}
	/** Whether every note has been handed out. */
	get done() {
		return this.next >= this.notes.length;
	}
	/** The notes not handed out yet that start before `until`, in start order. */
	take(until) {
		const due = [];
		for (;;) {
			const note = this.notes[this.next];
			if (note === void 0 || note.start_seconds >= until) return due;
			this.next += 1;
			if (note.end_seconds > this.offset) due.push(note);
		}
	}
};
var Player = class {
	synth;
	sampleRate;
	schedule;
	offset = 0;
	frames = 0;
	refusedCount = 0;
	tempos = [];
	nextTempo = 0;
	constructor(synth, sampleRate) {
		this.synth = synth;
		this.sampleRate = sampleRate;
	}
	/** How many notes the synth refused in this playback. */
	get refused() {
		return this.refusedCount;
	}
	/** The position of the next sample to render, in seconds of the piece. */
	get position() {
		return this.offset + this.frames / this.sampleRate;
	}
	/**
	* Stops whatever was playing and plays `notes` (sorted by start) from `offset` seconds, with
	* the piece's `tempos` (sorted by start) for the delay's note values.
	*/
	play(notes, offset, tempos = []) {
		this.synth.stop();
		this.schedule = new Schedule(notes, offset);
		const inForce = tempos.filter((tempo) => tempo.start_seconds <= offset).at(-1);
		this.tempos = tempos.filter((tempo) => tempo.start_seconds > offset);
		this.nextTempo = 0;
		if (inForce !== void 0) this.synth.scheduleTempo(0, inForce.seconds_per_quarter);
		this.offset = offset;
		this.frames = 0;
		this.refusedCount = 0;
		this.feed();
	}
	/** Stops at once. */
	stop() {
		this.schedule = void 0;
		this.tempos = [];
		this.synth.stop();
	}
	/** Hands the synth the notes due within the window, then renders the next block. */
	render(left, right) {
		this.feed();
		this.synth.render(left, right);
		this.frames += Math.min(left.length, right.length);
	}
	feed() {
		const now = this.position;
		for (let tempo = this.tempos[this.nextTempo]; tempo !== void 0 && tempo.start_seconds < now + 4;) {
			this.synth.scheduleTempo(Math.max(0, tempo.start_seconds - now), tempo.seconds_per_quarter);
			this.nextTempo += 1;
			tempo = this.tempos[this.nextTempo];
		}
		if (this.schedule === void 0) return;
		for (const note of this.schedule.take(now + 4)) {
			const start = Math.max(0, note.start_seconds - now);
			const end = Math.max(start, note.end_seconds - now);
			if (!this.synth.schedule(note, start, end)) this.refusedCount += 1;
		}
		if (this.schedule.done) this.schedule = void 0;
	}
};
// src/audio/synth-engine.ts
/** `Status::Ok` of the C ABI. */
var STATUS_OK = 0;
var EXPORTS = [
	"memory",
	"synth_abi_version",
	"synth_new",
	"synth_schedule",
	"synth_set_param",
	"synth_set_reverb",
	"synth_set_effect",
	"synth_schedule_tempo",
	"synth_set_kernel",
	"synth_kernel",
	"synth_wave_preview",
	"synth_filter_response",
	"synth_clear",
	"synth_render"
];
function isSynthExports(candidate) {
	return EXPORTS.every((name) => name in candidate);
}
var SynthEngine = class {
	exports;
	handle;
	view;
	/**
	* Instantiates synchronously, which is the only way inside an AudioWorklet constructor. Refuses
	* a module built for another version of the ABI, rather than misreading it.
	*/
	constructor(module, sampleRate) {
		const instance = new WebAssembly.Instance(module, {});
		if (!isSynthExports(instance.exports)) throw new Error("the WASM module does not export the synth ABI (rebuild it: cargo xtask wasm)");
		const version = instance.exports.synth_abi_version();
		if (version !== 15) throw new Error(`the WASM synth speaks ABI ${String(version)}, the page ${String(15)}: rebuild both`);
		this.exports = instance.exports;
		this.handle = this.exports.synth_new(sampleRate);
		if (this.handle === 0) throw new Error(`the WASM synth rejected sampleRate ${String(sampleRate)}`);
		this.view = new Float32Array(this.exports.memory.buffer);
	}
	/**
	* Schedules a note, with its patch, to start and end `startSeconds` and `endSeconds` from the
	* next sample to be rendered. Returns false if the synth refused it (a full queue or a bad
	* argument).
	*/
	schedule(note, startSeconds, endSeconds) {
		return this.exports.synth_schedule(this.handle, note.key, startSeconds, endSeconds, note.frequency_hz, note.velocity, note.patch) === STATUS_OK;
	}
	/** Sets one parameter of one patch. Returns false if refused (unknown, or out of range). */
	setParam(patch, param, value) {
		return this.exports.synth_set_param(this.handle, patch, param, value) === STATUS_OK;
	}
	/** Sets one reverb setting (`REVERB_PARAMS`). Returns false if refused. */
	setReverb(param, value) {
		return this.exports.synth_set_reverb(this.handle, param, value) === STATUS_OK;
	}
	/** Sets one chorus or delay setting (`EFFECT_PARAMS`). Returns false if refused. */
	setEffect(param, value) {
		return this.exports.synth_set_effect(this.handle, param, value) === STATUS_OK;
	}
	/**
	* Schedules a tempo change `startSeconds` from the next sample: the delay's note values follow
	* it. Returns false if refused (a full queue or a bad argument).
	*/
	scheduleTempo(startSeconds, secondsPerQuarter) {
		return this.exports.synth_schedule_tempo(this.handle, startSeconds, secondsPerQuarter) === STATUS_OK;
	}
	/**
	* Asks for a summation kernel (`KERNELS`). The synth builds its tables over the next render
	* calls and crossfades to them, so the sound changes after about a second; `kernel()` reports
	* the switch when it is done. Returns false if refused (an unknown number).
	*/
	setKernel(kernel) {
		return this.exports.synth_set_kernel(this.handle, kernel) === STATUS_OK;
	}
	/** The number of the kernel that is sounding now. */
	kernel() {
		return this.exports.synth_kernel(this.handle);
	}
	/**
	* Asks for a kernel and renders silent quanta until it is in use, so a waveform preview drawn
	* next shows it. Nothing sounds on an engine nobody plays, so this is only a way to run the
	* build. Gives up after `limit` quanta; returns whether the kernel is in use.
	*/
	settleKernel(kernel, limit = 2e3) {
		if (!this.setKernel(kernel)) return false;
		const silence = /* @__PURE__ */ new Float32Array(128);
		const right = /* @__PURE__ */ new Float32Array(128);
		for (let quanta = 0; quanta < limit && this.kernel() !== kernel; quanta += 1) this.render(silence, right);
		return this.kernel() === kernel;
	}
	/**
	* One cycle of the wavetable at `morph` (0 sine to 3 saw), as `samples` values, drawn by the
	* synth itself so the page needs no knowledge of the shapes. Empty if refused.
	*/
	wavePreview(morph, samples, pulseWidth = .5, family = 0) {
		const count = Math.min(Math.max(0, Math.floor(samples)), 512);
		return this.copyFrom(this.exports.synth_wave_preview(this.handle, family, morph, pulseWidth, count), count);
	}
	/**
	* The filter's response in decibels at `samples` frequencies spaced evenly on a log scale from
	* 20 Hz to 20 kHz, computed by the synth. Empty if refused (a setting out of range).
	*/
	filterResponse(setting, samples) {
		const count = Math.min(Math.max(0, Math.floor(samples)), 512);
		const pointer = this.exports.synth_filter_response(this.handle, setting.mode, setting.cutoffHz, setting.resonance, count);
		return this.copyFrom(pointer, count);
	}
	/** `count` samples at `pointer` in the WASM memory, copied; empty for a null pointer. */
	copyFrom(pointer, count) {
		if (pointer === 0) return /* @__PURE__ */ new Float32Array(0);
		if (this.view.buffer !== this.exports.memory.buffer) this.view = new Float32Array(this.exports.memory.buffer);
		const first = pointer / Float32Array.BYTES_PER_ELEMENT;
		return this.view.slice(first, first + count);
	}
	/** Stops every voice at once. */
	stop() {
		this.exports.synth_clear(this.handle);
	}
	/**
	* Renders into `left` and `right`, at most one quantum. The WASM memory never grows after
	* `synth_new`, but the view is re-created if it ever does, because a growth detaches the old one.
	*/
	render(left, right) {
		const frames = Math.min(left.length, right.length, 128);
		const pointer = this.exports.synth_render(this.handle, frames);
		if (pointer === 0) return;
		if (this.view.buffer !== this.exports.memory.buffer) this.view = new Float32Array(this.exports.memory.buffer);
		const first = pointer / Float32Array.BYTES_PER_ELEMENT;
		left.set(this.view.subarray(first, first + frames));
		right.set(this.view.subarray(first + 128, first + 128 + frames));
	}
};
// src/audio/synth-worklet.ts
var SynthProcessor = class extends AudioWorkletProcessor {
	engine;
	player;
	/** The refused count last reported, so a report is sent only when it grows. */
	reported = 0;
	/** The kernel last reported as sounding, so a report is sent only when it changes. */
	reportedKernel;
	constructor(options) {
		super();
		const { module, sampleRate } = options.processorOptions;
		this.engine = new SynthEngine(module, sampleRate);
		this.player = new Player(this.engine, sampleRate);
		this.port.addEventListener("message", (event) => {
			this.handle(event.data);
		});
		this.port.start();
	}
	handle(message) {
		if (message.type === "param") {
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
			this.engine.setKernel(message.kernel);
			return;
		}
		if (message.type === "play") {
			this.player.play(message.notes, message.offsetSeconds, message.tempos);
			this.reported = 0;
			const reply = {
				type: "started",
				contextTime: currentTime
			};
			this.port.postMessage(reply);
		} else {
			this.player.stop();
			this.port.postMessage({ type: "stopped" });
		}
		this.reportRefused();
	}
	reportRefused() {
		if (this.player.refused > this.reported) {
			this.reported = this.player.refused;
			const report = {
				type: "refused",
				count: this.reported
			};
			this.port.postMessage(report);
		}
	}
	reportKernel() {
		const active = this.engine.kernel();
		if (active !== this.reportedKernel) {
			this.reportedKernel = active;
			const report = {
				type: "kernel",
				active
			};
			this.port.postMessage(report);
		}
	}
	process(_inputs, outputs) {
		const left = outputs[0]?.[0];
		const right = outputs[0]?.[1];
		if (left !== void 0 && right !== void 0) {
			this.player.render(left, right);
			this.reportRefused();
			this.reportKernel();
		}
		return true;
	}
};
registerProcessor("bandtable", SynthProcessor);
