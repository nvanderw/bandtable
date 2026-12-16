// The worklet file of the package: `audioWorklet.addModule` loads one file and resolves no import,
// so the processor, the player and the engine are bundled into dist/worklet.js. The library itself
// is written by tsc (tsconfig.build.json), file for file.

import { defineConfig } from "vite";

export default defineConfig({
  build: {
    emptyOutDir: false,
    lib: {
      entry: "src/audio/synth-worklet.ts",
      fileName: (): string => "worklet.js",
      formats: ["es"],
    },
    minify: false,
    outDir: "dist",
    target: "es2022",
  },
});
