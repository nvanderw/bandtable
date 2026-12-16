/** What `bandtable-wasm` exports. The C-ABI names and status codes are owned by `crates/bandtable-wasm`. */
export interface SynthExports {
  readonly memory: WebAssembly.Memory;
  synth_abi_version(): number;
  synth_new(sampleRate: number): number;
  synth_schedule(
    handle: number,
    key: number,
    startSeconds: number,
    endSeconds: number,
    frequencyHz: number,
    velocity: number,
    patch: number,
  ): number;
  synth_set_param(handle: number, patch: number, param: number, value: number): number;
  synth_set_reverb(handle: number, param: number, value: number): number;
  synth_set_effect(handle: number, param: number, value: number): number;
  synth_schedule_tempo(handle: number, startSeconds: number, secondsPerQuarter: number): number;
  synth_set_kernel(handle: number, kernel: number): number;
  synth_kernel(handle: number): number;
  synth_wave_preview(handle: number, family: number, morph: number, pulseWidth: number, samples: number): number;
  synth_filter_response(handle: number, mode: number, cutoffHz: number, resonance: number, samples: number): number;
  synth_clear(handle: number): void;
  synth_render(handle: number, frames: number): number;
}
