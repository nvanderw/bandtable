// The synth's WASM module, fetched and compiled once and shared: the worklet instantiates it to
// play, and the page instantiates it to draw waveform previews (plans/archive/player.md, P.7).

const WASM_URL = "/mt_synth.wasm";

let compiled: Promise<WebAssembly.Module> | undefined;

async function compile(): Promise<WebAssembly.Module> {
  const response = await fetch(WASM_URL);
  if (!response.ok) {
    throw new Error(`cannot load ${WASM_URL}: HTTP ${String(response.status)}`);
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

/** The compiled module. A failed load is forgotten, so the next call tries again. */
export function synthModule(): Promise<WebAssembly.Module> {
  compiled ??= compile().catch((error: unknown) => {
    compiled = undefined;
    throw error;
  });
  return compiled;
}
