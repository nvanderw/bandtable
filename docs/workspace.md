# Workspace

What is in this repository, how its parts may depend on each other, and what they may depend on outside it.

## Crates and layering

| Crate | What it is | May depend on |
| :--- | :--- | :--- |
| `bandtable` | The synth: `no_std` + `alloc`, nothing allocated on the render path ([synth.md](synth.md)) | `libm` |
| `bandtable-wasm` | The C ABI around `bandtable` for an `AudioWorklet`, a `cdylib`; the one crate allowed `unsafe` | `bandtable` |
| `bandtable-proptest` | The property-test harness ([testing.md](testing.md)) | nothing |
| `xtask` | The automation: `cargo xtask check`, `wasm`, `codegen`, `soak`, `fix`, `release` | `bandtable`, `bandtable-wasm` |

`bandtable-proptest` is a dev-dependency of `bandtable`, and may be one of any crate, here or in a project that uses it.

`web/` is the npm package `bandtable`: `web/src/audio/` imports only itself and `web/src/generated/synth_params.ts`
([synth.md](synth.md)), and its tests may also import `web/src/testing/seeded.ts`. `web/src/bandtable.ts` is its one
entry point. It is built into `web/dist/`, which is never committed on a branch: `cargo xtask wasm` writes the module
there, `npm run build:library` the library and its declarations (tsc), and `npm run build:worklet` the worklet file, which
Vite bundles into one file with no import, as `audioWorklet.addModule` needs.

## Releases

One release is one version, for the three crates and the package alike: `[workspace.package] version` in the root
`Cargo.toml` and `version` in `web/package.json`, raised together in a commit of their own. `cargo xtask release` then
refuses a tree with changes that are not committed, a version the two manifests do not agree on, and a version already
tagged; runs every check; builds `web/dist/` from nothing; and makes two annotated tags:

- `vX.Y.Z` on the commit the crates are taken from, for a git dependency in Cargo;
- `web-vX.Y.Z` on a commit, child of that one, whose tree is the built package and nothing else: `package.json` without
  its `scripts` and `devDependencies` (npm would try to build a git dependency that has a `build` script), the README,
  the [MIT License](../LICENSE), the [notices for the bundled math library](../web/THIRD-PARTY-NOTICES.txt) and `dist/`.
  A project installs it by git, with no Rust toolchain.

It pushes nothing: `git push origin vX.Y.Z web-vX.Y.Z` is done by hand. The repository is private, so a project that
takes it needs read access by SSH (`ssh://git@github.com/nvanderw/bandtable.git`).

## Dependencies

The synth and its harness are our own code. A third-party crate or npm package is added only with the owner's approval,
and an approved crate is pinned once in the root `Cargo.toml`, with a comment giving the reason and the approval, and listed
in the ledger of `deny.toml` with its transitive crates in the same commit. `cargo deny check` refuses any crate not in it.

Approved today:

- `libm` (`bandtable`), for `sin` and `pow` in `no_std`, and `rustfft` (a dev-dependency of `bandtable`, for the
  alias-spectrum tests): numerical math libraries, approved on 2026-11-25.
- The Node tools of `package.json` and `web/package.json`: TypeScript with `@types/node`, `oxlint` with
  `oxlint-tsgolint` (its type-aware rules), `oxfmt`, `cspell`, Vitest, and Vite (which bundles the worklet file).
  `fast-check` is not approved, so
  `web/src/testing/seeded.ts` is our own.
- The Python tools of `requirements-dev.txt`: `tombi` (TOML) and `rumdl` (Markdown).
- Checking tools that are linked into nothing: `cargo-nextest`, `cargo-deny`.

## Generated code

A TypeScript type or table that mirrors a Rust one is never written by hand. `cargo xtask codegen` writes
`web/src/generated/synth_params.ts` from the Rust tables (patch settings, presets, kernels, effects, the note and tempo types,
the ABI version), and `cargo xtask check codegen` fails when it is stale.

## Automation is the same on every system

`cargo xtask` is plain Rust over `std::process` and `std::path`: no shell, no Unix tool, no npm script that runs one. Paths
are joined with `Path`, never with a separator in a string, and every text file is LF (`.gitattributes`).
