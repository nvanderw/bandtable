/** The module served at `url`, compiled. A failed load is forgotten, so the next call tries again. */
export declare function synthModule(url: string): Promise<WebAssembly.Module>;
