# AGENTS.md

`bandtable` is a band-limited wavetable synthesizer: a `no_std` Rust engine (`crates/bandtable`), its C ABI as a WASM module
for an `AudioWorklet` (`crates/bandtable-wasm`), a TypeScript package around it (`web/`), and the property-test harness that
tests it (`crates/bandtable-proptest`). [plans/README.md](plans/README.md) records where the project stands: start every
session there.

## Laws

### 1. Real time is a correctness requirement

- **The render path does no allocation, no locks, no I/O and no panics** ([docs/synth.md](docs/synth.md)). Everything is
  allocated in `Synth::new` or at setup; `tests/no_allocation.rs` holds it.
- **The sound does not change by accident.** A default is today's sound bit for bit; golden audio is recorded again only
  with `UPDATE_GOLDEN=1` and a reason in the commit message. A change to the sound lists a check by ear for the owner.
- **Band limits are invariants**: no harmonic above Nyquist at any pitch, and none above N/8 in a table of N samples.
- **Determinism.** Randomness is seeded (the synth's seed, the note's key); no global or thread-local generator. Floats are
  compared with tolerances, never bit for bit across platforms.

### 2. Write it ourselves, and keep it small

- **No new dependency without the owner's approval** ([docs/workspace.md](docs/workspace.md), "Dependencies"): not a Cargo
  crate, not an npm package. An approved crate goes in the root `Cargo.toml` and in the ledger of `deny.toml` with its
  transitive crates, in the same commit.
- **Solve the concrete problem.** No framework ahead of need. Flatten control flow with early returns and `let ... else`,
  and delete dead code outright.
- **Small units.** Functions within `clippy.toml` (at most 50 lines, cognitive complexity 15, 5 arguments) and
  `.oxlintrc.json` (65 lines, complexity 10, depth 3, 5 parameters); files under 350 lines of production code. Per-sample DSP
  and inner loops stay flat and branch-light.

### 3. Layering

- The crates and what each may depend on are in [docs/workspace.md](docs/workspace.md). `bandtable` and
  `bandtable-proptest` depend on no crate of ours; `bandtable-wasm` only on `bandtable`.
- **`web/src/audio/` imports only itself and the generated tables**; its tests may also import `web/src/testing/seeded.ts`.
  The worklet's files use no `document` or `window`. Lint rules hold both.
- **A TypeScript mirror of a Rust table is never written by hand**: `cargo xtask codegen` writes
  `web/src/generated/synth_params.ts`.
- **Pure module facades.** A multi-file Rust module (`foo.rs` with `foo/*.rs`) keeps its child modules private and
  re-exports a small facade with `pub use`; no implementation in the facade file, and no `mod.rs`.

### 4. Invariants by construction

- **If a situation cannot occur, write no code for it**; if it can, handle it once at the boundary (the C ABI, a setting's
  range). Invariant-bearing fields are private, with `const fn` getters, so an illegal state cannot be built.
- **Property-test every law** with `bandtable-proptest` (Rust) and `web/src/testing/seeded.ts` (TypeScript)
  ([docs/testing.md](docs/testing.md)): round trips, ranges, constructor invariants, model-based tests of stateful code.
  Commit the regression files. A failure found but not fixed becomes a known failure with its plan step.
- **Never weaken a gate**: no `#[allow]`, no relaxed lint, no edited golden value without a reason in the commit.

## Workflow

- **Work on `main`**, after `git status -sb` and a fast-forward from `origin/main`. Commits are atomic and each passes
  `cargo xtask check`. Never force-push or rewrite pushed history, never skip hooks, never stage blindly. Ask before pushing.
- **Before a commit**: `cargo xtask fix`, then `cargo xtask check` (or `cargo xtask check <target>` in the inner loop:
  `arch`, `fmt`, `clippy`, `test`, `rust`, `deny`, `toml`, `docs`, `spell`, `codegen`, `wasm`, `linters`, `web`).
- **Plans**: the commit that completes a step ticks its boxes and updates its plan's status and
  [plans/README.md](plans/README.md). A departure from a plan updates the plan in the same commit.
- **Upfront alignment**: a choice of architecture, sound or API with real trade-offs is put to the owner with a
  recommendation first.
- **Edit files with file tools**, never `sed`, `awk`, `perl` or shell redirection.

## Style

- **Every file**: at most 127 characters a line, LF only, American English (`.cspell.json` holds the extra words). Comments
  say why, give invariants and cite sources; they never restate the code or describe what it used to do. Cite `docs/` and
  `plans/`, never this file.
- **Rust**: edition 2024 on the toolchain pinned in `rust-toolchain.toml` (a bump is its own commit). `clippy::all`,
  `pedantic`, `nursery` and `cargo` are denied, with the no-panic, checked-arithmetic and exhaustiveness lints of the root
  `Cargo.toml`: no `unwrap`, `expect`, `panic`, indexing, `as` or unchecked arithmetic outside tests. Suppress only locally,
  with `#[expect(clippy::..., reason = "...")]`. `unsafe` only in `bandtable-wasm`'s FFI and the test allocator, under
  `#[expect]`. `rem_euclid`, never `%`; `const fn` on pure constructors and getters; derives in alphabetical order.
- **TypeScript**: only `.ts` files, explicit `.ts` relative imports, inline `type` specifiers, no `enum`, explicit
  `public`/`private` and `readonly`, explicit return types, exhaustive `switch`, `kebab-case` file names, `strictCamelCase`,
  `PascalCase` or `UPPER_CASE` identifiers, no `console`.
- **TOML and Markdown**: formatted by `tombi` and `rumdl`; one `#` heading per Markdown file, a language on every fence.
