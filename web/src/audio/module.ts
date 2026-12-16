// The synth's WASM module, fetched and compiled once per address and shared: the worklet
// instantiates it to play, and a page may instantiate it again, for example to draw waveform
// previews (plans/archive/player.md, P.7). Where the module is served is the caller's to say.

const compiled = new Map<string, Promise<WebAssembly.Module>>();

async function compile(url: string): Promise<WebAssembly.Module> {
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`cannot load ${url}: HTTP ${String(response.status)}`);
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

/** The module served at `url`, compiled. A failed load is forgotten, so the next call tries again. */
export function synthModule(url: string): Promise<WebAssembly.Module> {
  const known = compiled.get(url);
  if (known !== undefined) {
    return known;
  }
  const loading = compile(url).catch((error: unknown) => {
    compiled.delete(url);
    throw error;
  });
  compiled.set(url, loading);
  return loading;
}
