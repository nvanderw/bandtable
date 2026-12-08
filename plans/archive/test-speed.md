# Test speed

> **Parent:** [plans/README.md](../README.md) (side track) · **Index:** [plans/README.md](../README.md)
> **Status:** Done (T.1 to T.7: 189.1 s to 9.7 s, and `cargo xtask soak`; `cargo xtask check` passes through `wasm`, and
> the owner waived its web steps) · **Last updated:** 2026-12-06

`cargo test --workspace --all-features` (step 9 of `cargo xtask check`, and the `check-tests-rust` job on three operating
systems) took **191 s** with every binary already built. Almost all of it is `mt-synth` code running unoptimized. One profile
setting brings it to **17 s**; the other steps bring it to about **10 s** and restore one property's full case count.

## How it was measured

- WSL2 Ubuntu on the owner's machine (16 cores, 30 GB), Rust 1.100.0, `CARGO_TARGET_DIR=~/mt-target`, warm build cache, so
  the times are test execution, not compilation. Commit `a7793d4`.
- Per-test times come from the test harness's `--report-time` (unstable, enabled with `RUSTC_BOOTSTRAP=1` for this
  measurement only), running each test binary from its crate directory as `cargo test` does.
- Profile changes were tried with `cargo --config 'profile.dev.package.<crate>.opt-level=N'` in a copy of the target
  directory, so nothing in the repository changed.
- Not measured: Playwright (`cargo xtask e2e`), the `#[ignore]` full-corpus tests (they need `data/`), the Python unittest
  suite, and cold compiles on CI. Vitest (170 tests) takes 3 s and is not a bottleneck.

## What takes the time

`cargo test` runs the test binaries **one after another**. Within a binary, tests run in parallel. So a binary takes about as
long as its slowest test (or its total time divided by the thread count, if that is longer), and the run takes the sum over
binaries.

| Binary | Before | Slowest test (before) |
| :--- | ---: | :--- |
| `mt-synth` `tests/alias_spectrum.rs` | 98.1 s | `the_wave_families_have_no_alias_energy_at_any_pitch_or_position`: 98.0 s |
| `mt-synth` unit tests (195) | 50.6 s | `a_build_in_any_sequence_of_steps_equals_the_eager_build`: 48.6 s |
| | | `whatever_the_routes_the_output_stays_finite_and_bounded`: 47.4 s |
| | | `random_sequences_agree_with_the_reference_model` (voice pool): 46.6 s |
| `mt-synth` `tests/no_stuck_notes.rs` | 15.9 s | `the_same_holds_when_settings_are_edited_while_notes_sound`: 15.9 s |
| `mt-server` unit tests | 5.2 s | `the_wav_download_follows_the_sound` (renders through the synth): 5.1 s |
| Doc-tests, 9 crates | 4.5 s | none: no crate has a doc-test |
| `mt-cli` unit tests | 4.5 s | `a_tuning_changes_the_audio_…` (renders through the synth): 4.6 s |
| `mt-synth` `families`, `effects`, `golden_audio` | 5.9 s | |
| `xtask` | 1.9 s | `workspace_passes_all_arch_checks`: 1.9 s |
| everything else (24 binaries) | < 1.5 s | the parsers, IR and manifest tests take milliseconds |
| **Wall clock** | **190.9 s** | |

Findings:

1. **The synth runs at `opt-level = 0`.** The workspace has no `[profile]` section, so `mt-synth`'s DSP, its wavetable
   inverse FFTs (V.4) and the `rustfft` dev-dependency used by the spectrum tests are all unoptimized. Every slow test above is
   synth work, including the `mt-server` and `mt-cli` render tests.
2. **The wavetables are rebuilt over and over.** A full `Wavetables` set is 4 shapes × 28 tables, one 4096-point inverse FFT
   each. The three slow unit properties build a set **in every case**: 256 cases each; `play` in `voice.rs` and `pool` in
   `voice_pool.rs` call `Wavetables::default()`; `builds_in_steps` rebuilds a kernel by design. `alias_spectrum.rs` builds a
   `Synth`, so a set, for every kernel of every check: about 59 checks × 6 kernels = 354 syntheses, each with a 32,768-point
   `f64` FFT.
3. **One test is the critical path of its binary.** `the_wave_families_…` loops over 3 families × 2 positions × 3 pitches
   × 6 kernels = 108 renders in one test, so 15 cores sit idle while it runs.
4. **A test already works around finding 1.** `no_stuck_notes.rs` drops from 256 cases to 24 when `debug_assertions` is on,
   because each case renders seconds of audio. Debug test runs check less than the property claims.
5. **Doc-tests cost 4.5 s and test nothing.** `rustdoc` runs for 9 crates that contain no doc example (the only fenced blocks
   are `text`).

## Measured effect of the profile change

| `mt-synth` and `rustfft` at | Test run | Rebuild after the change (once) | Recompiling `mt-synth` and its tests |
| :--- | ---: | ---: | ---: |
| `opt-level = 0` (today) | 190.9 s | | 2.8 s |
| `opt-level = 1` | 29.8 s | 9.6 s | not measured |
| `opt-level = 3` | **16.8 s** | 10.0 s | 7.4 s |

At `opt-level = 3`, `alias_spectrum` falls to 3.3 s, the `mt-synth` unit tests to 3.3 s, `no_stuck_notes` to 0.6 s, and
`mt-server` and `mt-cli` to under 1 s. `no_stuck_notes` with its full 256 cases takes 5.0 s.

Each edit to `mt-synth` costs about 4.6 s more to compile, and each test run saves about 174 s. Only the inner loop of someone
editing synth code and running a single fast test gets slower.

## T.1 Optimize the synth in the dev profile

In the root `Cargo.toml`:

```toml
# The synth's tests render seconds of audio and build wavetables by FFT: at opt-level 0 the Rust
# tests take minutes, at 3 about ten seconds (docs/testing.md, "Test speed"). Debug assertions and
# overflow checks stay on, so checked arithmetic is still tested. `rustfft`'s own dependencies need
# no entry: its generic code is instantiated in `mt-synth`'s test crates.
[profile.dev.package.mt-synth]
opt-level = 3

[profile.dev.package.rustfft]
opt-level = 3
```

- Applies to the library and to its unit and integration test targets. `debug-assertions` and `overflow-checks` stay `true`,
  so checked arithmetic and debug assertions keep running in tests.
- Also speeds up `cargo run -p mt-server` and `mt-cli render` in dev builds, since they link the optimized synth.
- Cost: optimized code is harder to step through in a debugger (variables optimized out). `opt-level = 1` keeps more of it
  readable at 30 s per run; 3 is recommended.
- `rustfft`'s own dependencies need no entry: its generic code is instantiated in `mt-synth`'s test crates.

Acceptance:

- [x] `cargo test --workspace --all-features` passes and takes under 20 s on the reference WSL2 machine (warm cache):
      16.7 s, from 189.1 s (mean of three runs).
- [x] `cargo xtask check` passes (`tombi` formats the new tables). Under WSL2 every step through `wasm` passes, `toml`
      included. The owner waived `linters`, `html`, `css`, `web` and `e2e` on 2026-12-06: CI has been broken for a while,
      and `node_modules` holds only Windows builds of its native packages. This track changes no file under `web/` or
      `tools/linters/`.
- [x] docs/build-and-check.md (or docs/testing.md) says which crates are optimized in the dev profile and why
      (docs/testing.md, "Test speed").

## T.2 Run the full case count of `no_stuck_notes` in every build

- [x] Remove the `cfg!(debug_assertions)` branch from `config()` in `crates/mt-synth/tests/no_stuck_notes.rs`; it exists only
      because of finding 1. The properties then run 256 cases, as documented. (`config()` is gone too: the properties use
      `check!`.)
- [x] Adds about 4.4 s to the run (measured: 5.0 s for the three properties at opt-level 3). **Owner's choice**: full coverage
      (recommended) or keep 24 cases and the shorter run. Full coverage taken: the run went from 16.7 s to 21.2 s, and T.6
      brings `no_stuck_notes` back to 1.1 s.
- [x] Added after review: the reverb property `any_settings_stay_finite_and_die_away` (`reverb/engine.rs`) ran 24 cases in
      every build. It now runs the full count too: 256 cases take 0.20 s on one thread and 0.03 s with T.6.

## T.3 Split the serial wave-family alias test

- [x] Split `the_wave_families_have_no_alias_energy_at_any_pitch_or_position` into one test per family (Sync, Formant,
      Tilt), so the test harness runs them in parallel. Same cases, same assertions.
- [x] Expected: `alias_spectrum` from 3.3 s to about 1.1 s (the next-slowest test there is the pulse widths, 1.1 s).
      Measured: 3.36 s to 1.63 s; the binary is now bound by its total CPU, not one test.

## T.4 Build the wavetables once per property, not once per case

- [x] In `voice.rs` (`play`) and `voice_pool.rs` (`pool`), build `Wavetables` once per test and pass it to the case,
      as `a_build_in_any_sequence_of_steps_equals_the_eager_build` already does for its expected tables. The tables are
      immutable, so sharing them changes nothing in what is tested.
- [x] Expected: about 1.2 s each at opt-level 3. Little wall-clock gain on 16 cores, but less CPU time on the 3–4-core CI
      runners, where the 195 unit tests compete for cores. Measured on the `mt-synth` unit binary with properties on one
      thread: CPU 14.3 s to 11.2 s (−22%), wall clock unchanged at 3.6 s.

Lower priority than T.1–T.3.

## T.5 Stop running empty doc-tests

No crate has a doc-test, but `rustdoc` compiles and runs nine empty doc-test crates, 4.5 s, about a quarter of the run after
T.1. Two ways, **owner's choice**:

- **`doctest = false` in each library's `[lib]`** (recommended): the switch sits in the crate where someone would add a doc
  example, so it is easy to find and turn back on. `cargo test` and `cargo xtask check test` stay the same command.
- **`--lib --bins --tests` in the `test` step** of `xtask/src/check/steps.rs`: one edit, but plain `cargo test` would still run
  doc-tests that `xtask check` skips.
- [x] Apply the chosen option; `cargo test --workspace --all-features` no longer prints `Doc-tests` lines.
      `doctest = false` in each of the nine libraries (the recommended option): 19.4 s to 15.8 s.
- [x] docs/testing.md says doc examples are not run, and how to turn them on for a crate that gets one.

## T.6 Run the random cases of a property in parallel

After T.1, the slowest test in the `mt-synth` unit binary is a single property, and so is the slowest in `no_stuck_notes`.
Each property runs its 256 cases on one thread, so the binary waits on it while the other cores sit idle. Measured at
opt-level 3, one test at a time:

| Binary | CPU, all tests | Slowest test | Is it a property? |
| :--- | ---: | ---: | :--- |
| `mt-synth` unit tests | 11.6 s | 2.95 s `with_feedback_below_one_the_echoes_always_die_away` | yes (`delay_impulse_decays`) |
| | | 2.79 s `a_table_by_transform_equals_the_table_by_summing_…` | yes (`synthesis_equals_summation`) |
| `alias_spectrum` | 5.8 s | 3.21 s `the_wave_families_…` | no: a plain loop (T.3) |
| `no_stuck_notes` (256 cases, T.2) | about 15 s | about 5 s per property | yes, all three |
| `xtask` | 2.1 s | 1.92 s `workspace_passes_all_arch_checks` | no: one walk of the workspace |

**Why it is safe.** `mt_proptest::run` seeds case `i` with `ChaCha8Rng::from_seed(base + i)`, so no case depends on another.
The runner can hand out case numbers from a shared counter to workers made with `std::thread::scope`, and keep the
**lowest** failing case. A worker stops taking cases above the lowest failure so far. Every case below it has already been
taken and finishes before the join, so the failure reported is exactly the one the serial runner finds first. Shrinking
then starts from the same trace and runs serially as it does now. The result, the shrunk counterexample and the regression
line are the same bit for bit; only the order in which cases are evaluated changes.

**What it needs.**

- `generate` and `property` become `Fn(...) + Sync` in `run` and `check_with`. Values are generated inside the worker, so `T`
  needs no `Send`. None of the 130 call sites captures a `Cell`, `RefCell` or `Rc`. The only properties near files
  (`mt-server`'s `route_handler_never_panics`) read a fixture built before the property starts. The compiler confirms the
  rest.
- `std` only (`thread::scope`, `AtomicU64`, `Mutex`; the counter is 64-bit so that workers taking numbers past a `u32`
  case count cannot wrap it), so `mt-proptest` stays a dependency-free leaf. Threads inherit the
  test's output capture, so failure messages still show under the right test.
- Regression replay stays serial: a few lines per property, and the order of those lines is part of the file's meaning.
- **Worker count, with no setup:** by default, as many workers as the machine the tests run on can run at once:
  `std::thread::available_parallelism()`, read once per property. It is the same source the test harness uses for its own
  thread count. On Linux it honors the CPU affinity mask and cgroup CPU quotas, so a CI runner or a container with a CPU
  limit gets its real share, not the host's core count. Where the platform cannot report it (it returns `Err`), the runner
  uses one worker, today's behavior. Nobody has to set anything.
- `MT_PROP_THREADS` is only an override, read like `MT_PROP_CASES` and `MT_PROP_SEED`. `1` gives the serial runner, for
  stepping through a property in a debugger.
- Spawning 16 threads costs microseconds, so the 100 or so cheap properties lose nothing worth measuring. Running more
  threads than cores alongside the harness's own costs only context switches.

Acceptance:

- [x] A property in `mt-proptest`: for random failing predicates, the parallel runner returns the same `Failure` (origin,
      counterexample, choices) as the runner with one thread (`many_threads_report_the_same_failure_as_one`).
- [x] A test that a property passing at one thread passes at many, and that the case count is honored exactly
      (`many_threads_run_exactly_the_case_count`).
- [x] With no environment variable set, the worker count is `available_parallelism()` (one if it is unavailable);
      `MT_PROP_THREADS` overrides it. The choice is one small pure function of those two inputs, unit tested
      (`thread_count`; `0` or text that is not a number is no override). The count is the new `Config::threads`;
      `Config::in_memory` uses one.
- [x] `cargo xtask check` passes with no change at any call site beyond what the `Sync` bound forces. No call site needed a
      change. Every step through `wasm` passes; the owner waived the web steps (see T.1).

**Expected gain.** On the reference machine (16 cores), the `mt-synth` unit binary goes from 3.3 s to about 1 s (11.6 s of CPU
over 16 cores), and `no_stuck_notes` at 256 cases from 5 s to about 1 s. That makes T.2's full coverage nearly free.
On CI's 3–4-core runners the gain is small: the `mt-synth` unit binary is already bound by total CPU (11.6 s over 4 cores
≈ 2.9 s, the same as its slowest test). There the levers that help are the ones that cut CPU: T.1 and T.4.

## T.7 Soak: unbounded property cases

Added with the owner after T.6. With cases running in parallel, more of them is cheap: the whole run at 512 cases per property
took 11.6 s (77 s of CPU), at 1024 15.6 s (140 s of CPU). At 2048 the reverb property failed twice: once a window too short
in the test (fixed), once a decay the engine gets wrong (synth-polish P.6). 256 stays the count of every run, because CPU
roughly doubles with each doubling of the count and CI's 3–4-core runners are bound by it; deeper runs are separate.

- [x] `cargo xtask soak`: rounds of `cargo test --workspace --all-features` with `MT_PROP_CASES=4096` and
      `MT_PROP_SEED = round × 4096`, so each round runs new cases of every property, until a test fails;
      `--rounds N` stops after N rounds. A failure prints the variables that replay its round.
- [x] `--no-fail-fast` in each round, so a failing test binary does not stop the round before the other properties run.
- [x] Unit tests: the argument parsing (`--rounds` above 0) and that rounds cover consecutive ranges of cases.
- [x] Measured: one round takes 77 s on the reference machine. Round 1 (`MT_PROP_SEED=0`) found three failures that 256 cases
      never reach, all recorded in plans/archive/synth-polish.md: the reverb decay (P.6), a tiny negative unison gain (P.7) and
      a stuck note under edits (P.1, `no_stuck_notes_with_edits`, case 2716).
- [x] docs/testing.md says how and when to soak, and what to do with what it finds.

Not done, by the owner's choice: a scheduled CI job running `cargo xtask soak --rounds 1`. It would need a scheduled trigger
in the CI generator (`xtask/src/ci/`), and a round can fail on recorded bugs nobody is fixing yet; soaking stays a local
command.

## Considered and not proposed

- **A parallel test runner** (a `cargo` plugin) would run tests from different binaries in parallel, so the run would take
  only as long as its slowest single test. It is an unapproved tool (docs/dependencies.md), and after T.1–T.3 the binaries
  run back to back in about 15 s, so the gain is small. Worth asking about only if the test count grows.
- **`[profile.test] opt-level` for the whole workspace**: every other crate's tests already run in milliseconds, so this would
  only slow down compiles.
- **Fewer kernels or cases in `alias_spectrum`**: the cost is the opt-level, not the coverage; after T.1 it runs in 3.3 s.

## Expected result

| After | Wall clock (warm, 16 cores) |
| :--- | ---: |
| Today | 190.9 s |
| T.1 | 16.8 s (measured) |
| T.1 + T.2 + T.3 + T.5 | about 14–15 s (estimate) |
| T.1 to T.6 | about 10 s (estimate) |

## Measured result

`cargo test --workspace --all-features`, WSL2 on the reference machine, warm build, mean of three runs, each step on top of
the ones before. CPU is the user and system time of the whole run.

| After | Wall clock | Change | CPU |
| :--- | ---: | ---: | ---: |
| Before (commit `a7793d4`) | 189.1 s | | |
| T.1 opt-level 3 for `mt-synth` and `rustfft` | 16.7 s | −172.4 s | |
| T.2 full 256 cases in `no_stuck_notes` | 21.2 s | +4.5 s | |
| T.3 one alias test per family, T.4 shared wavetables | 19.4 s | −1.8 s | 36.4 s |
| T.5 no doc-tests | 15.8 s | −3.6 s | 34.0 s |
| T.6 parallel property cases | 9.7 s | −6.1 s | 45.7 s |

- **In all: 189.1 s to 9.7 s, 19.5 times faster, with more coverage** (`no_stuck_notes` back to 256 cases).
- T.4's gain is CPU, not wall clock: the `mt-synth` unit binary on one property thread fell from 14.3 s to 11.2 s of CPU.
- T.6 raises total CPU by about 12 s: threads wait on each other, and properties that pass in microseconds now spawn
  threads. The wall clock is what each run costs, so it is the right trade on a workstation. On a 4-core CI runner it gains
  little (the plan's estimate), and the extra CPU is the reason to check there before relying on it.
- After T.6 the slowest binaries are `xtask` (1.9 s, one walk of the workspace), `alias_spectrum` (1.7 s), the `mt-synth`
  unit tests (1.1 s, from 3.2 s) and `no_stuck_notes` (1.1 s, from 5.0 s).
