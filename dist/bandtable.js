// The package's one entry point: what a TypeScript project imports from "bandtable". The worklet
// file and the WASM module are not code to import but files to serve, so they are entries of their
// own in package.json ("bandtable/worklet.js", "bandtable/bandtable.wasm").
export { synthModule } from "./audio/module.js";
export { Player, WINDOW_SECONDS } from "./audio/player.js";
export { Schedule } from "./audio/schedule.js";
export { RENDER_QUANTUM, SynthEngine } from "./audio/synth-engine.js";
export { Transport } from "./audio/transport.js";
export * from "./generated/synth_params.js";
