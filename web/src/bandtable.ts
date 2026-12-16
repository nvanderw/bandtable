// The package's one entry point: what a TypeScript project imports from "bandtable". The worklet
// file and the WASM module are not code to import but files to serve, so they are entries of their
// own in package.json ("bandtable/worklet.js", "bandtable/bandtable.wasm").

export { synthModule } from "./audio/module.ts";
export { Player, type Synth, WINDOW_SECONDS } from "./audio/player.ts";
export { Schedule, type Timed } from "./audio/schedule.ts";
export { RENDER_QUANTUM, SynthEngine } from "./audio/synth-engine.ts";
export { type PatchSetting, type SynthSettings, Transport, type TransportOptions } from "./audio/transport.ts";
export * from "./generated/synth_params.ts";
