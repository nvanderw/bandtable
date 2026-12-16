# Testing

How code is made testable, where tests live, which kinds of test are expected, and the property-test harness
`bandtable-proptest`.

## Everything is unit testable

- Design for testing:
  - Use pure functions over plain data.
  - Push I/O, clocks, randomness and the audio device to the edges, and pass them in as parameters (`rng`, `sample_rate`).
- Code that can only be tested end to end is a design bug.

## Where tests live

- Unit tests sit next to the code, in `#[cfg(test)] mod tests` in the same file.
- Tests that cross modules go in the crate's `tests/` directory.

## Property-based tests wherever a law can be stated

Use our own small harness, `bandtable-proptest`: a seeded generator, shrinking, and a failing-case file that is committed.
It has no dependency of its own. Property-test:

- algebraic laws;
- round trips (a setting written then read back);
- the invariants that constructors guarantee;
- "never panics on any input" for every function that takes untrusted input;
- model-based tests for stateful code such as the synth's voice pool.

Example-based tests come on top of these, to pin down specific facts.

- **Commit the harness's regression files** (the shrunk failing cases). They should keep running forever.
  - A line is the draws of a case, then `#` and the case's `Debug` form. The draws mean what today's generator makes of
    them, so a change to a generator can turn an old line into another case without anyone noticing.
  - Therefore a replay whose case no longer prints as the line says rewrites the comment, and the file shows as changed in
    `git status`. When a test run leaves a regression file changed, look at the diff: if the case is no longer the one that
    once failed, find its draws again for the new generator; if only the `Debug` form changed, commit the file.
- **Random draws favor the edges.** One random draw in eight is an end of its range (so a list is empty or full, and a
  byte is 0 or 255), and for `i64_in` and `i32_in` also -1, 0 or 1, moved into the range when outside it. A draw over
  all of `i64` (`any_u64`) stays uniform. Only the value is recorded, so a regression line replays as before; but a seed
  and a case number name a case only for the harness that drew it, and the committed lines are what keep their meaning.
  A bug at an inner value of one range and the end of another, as in a 7 × 1001 grid, is still a rare case; a small domain
  is better checked whole.
- **A small domain is checked whole with `check_all!`**, in place of `check!`: it runs every case the generator can make,
  in lexicographic order of the draws, so the law is proved for the generator's domain rather than sampled. That is the
  generator's domain, not the type's: a float drawn as thousandths is proved on that grid only, and a range the generator
  stops at is a bound of the proof; say which in the test. A generator used by `check_all!` should make each value from
  one trace only, or the walk runs it twice. `check_all!` refuses a domain with an unbounded draw (`any_u64`) or with
  more than 2²⁰ cases, and ignores `BANDTABLE_PROP_SEED` and `BANDTABLE_PROP_CASES`. Use it where the domain is under the
  cap and the whole walk takes about a second or less in a debug build; a larger or slower one stays sampled. Regression
  lines and known failures are replayed first, as with `check!`, and a known failure is exact here: the walk skips the
  listed cases and fails on any other.
- **A property can climb a score.** A property that returns `bandtable_proptest::Scored { score, verdict }` in place of a
  `bool`, `()` or `Result` gets, after its random cases, as many evaluations of search: mutants of the best case so far (a
  draw moved by 1, 2, 4 … steps, set to an edge, redrawn, the draws after it redrawn, a list element repeated or deleted), in
  batches of a fixed size, so the result does not depend on the thread count. The score is maximized, so it should rise
  toward a failure: a peak that must stay under a bound, a shortfall in decibels. A failure names its phase (`random case
  N` or `search evaluation N`) and is shrunk like any other; a NaN score counts as none.
  - **A score helps only where it has a slope**: where it changes from case to case on the way to the failure, as a peak,
    a gain or a decibel figure does. On a planted bug of one case in 112,755 with a smooth slope, 256 random cases and 256
    evaluations of search find it at 255 seeds of 256, where 4096 random cases find it at none. A yes-or-no fact ("a voice
    is still held") gives a score no slope, and climbing it is a random walk: such a property returns its verdict alone.
  - Give a score where the property already computes the figure its bound is checked on. The search doubles the
    property's evaluations, so a slow property with no slope pays for nothing.
- **The shrinker deletes whole elements of a list**, because `Source::vec_of` records which draws made each element. Build
  lists with `vec_of`, and not with a length drawn by hand and a loop, or a failing case keeps its elements. For text over
  an alphabet, or a list over a few values, `Source::picks` is `vec_of` with one choice per element.

## Tests are deterministic and platform independent

- No wall clock and no network.
- No dependence on the order of a directory listing: sort it.
- No hard-coded path separators.

## The package

The package's TypeScript is tested with Vitest, in Node.

- Property tests in `web/` use `src/testing/seeded.ts` (a seeded generator and `check`).
- `web/src/audio/synth-engine.test.ts` runs the real WASM module, built by `cargo xtask wasm`. Without it the test file
  fails, never skips; `cargo xtask check` builds the module before the package's tests.
- The worklet in a real browser is not tested here: a host's own browser tests cover it.
- Listening is not automated: a step that changes the sound still lists a check by ear for a person.

## Test speed

The Rust tests take a few seconds once built: `cargo nextest run --workspace --all-features`, which is the `test` step of
`cargo xtask check` ([plans/archive/test-speed.md](../plans/archive/test-speed.md) and
[plans/property-search.md](../plans/property-search.md), G.4, record how they got there). What keeps them there:

- **`cargo-nextest` runs the tests**, each in a process of its own, as many at once as the machine has cores; `cargo test`
  runs one test binary after another. No test shares state with another, so both give the same results, and
  `cargo test` still works for one test or an `--ignored` one. nextest runs no doc-tests (see "Doc-tests are off" below).
- **The crates whose tests do heavy work are optimized in the dev profile** (`opt-level = 3`, in the root `Cargo.toml`):
  `bandtable`, `rustfft` and `libm`, because the synth's tests render seconds of audio and build wavetables by FFT (at
  `opt-level = 0` they took three minutes, and `libm`'s `pow` alone was half of building a table). Optimization does not
  change a float result in Rust, and debug assertions and overflow checks stay on. The price: a debugger shows fewer of
  their variables.
- **Profile before cutting anything.** When the run grows, find where the time goes and make that cheaper, not the
  coverage smaller. On Linux (including WSL2), `perf` (`linux-tools-generic`, run as root) on a test binary built with
  `RUSTFLAGS="-C force-frame-pointers=yes"` into a separate target directory gives whole call stacks with
  `perf record --call-graph fp`; DWARF stacks come out cut short. G.4 found this way that a family build rebuilt the tables
  already in use and that a loudness bisection measured 24 points where 6 decide it. Keep a change to the synth's tables
  bit for bit when it is only meant to be faster: a hash of every sample and gain of every kernel and family, before and
  after, shows it.
- **Property cases run in parallel.** `bandtable-proptest` runs a property's random cases on as many threads as the machine
  can run at once (`std::thread::available_parallelism`, which honors CPU limits on CI runners and containers). Each case's
  seed depends only on its number, and the runner reports the lowest failing case, so the result is the same as on one
  thread. Generators and properties are therefore `Sync`. `BANDTABLE_PROP_THREADS=1` runs the cases on the test's own
  thread, for a debugger.
- **Shared fixtures are built once per test, not once per case.** A property that needs wavetables or another immutable fixture
  builds it before `check!` and borrows it inside.
- **A slow loop over independent checks is split into one test per item**, so the harness runs them in parallel (the wave
  families in `alias_spectrum.rs`).
- **Doc-tests are off.** No crate has a doc example, and nextest runs none. Each library's `[lib]` sets `doctest = false`, so
  that a plain `cargo test` does not build empty doc-test crates either. A crate that gets its first doc example deletes
  that setting, and the same change adds `cargo test --doc` as a step of `cargo xtask check`: without it nothing would
  compile or run the example.
- **No test lowers its case count in a debug build.** If a property is too slow to run its full count, make the code under test
  faster, or optimize its crate in the dev profile.

**A property runs 256 random cases unless it sets its own count; `cargo xtask soak` looks further.**
`check!(name, generator, property, cases = N)` runs N in place of 256, and `BANDTABLE_PROP_CASES` scales N in the same
proportion (`N × BANDTABLE_PROP_CASES / 256`), so soak still gives every property the same share. A property may run fewer
cases only when something else covers what the dropped cases did (its domain walked whole, the edges drawn, a score climbed),
the test says which, and the change records the count before and after and the measurement that shows nothing is lost; never
only to save time. A property with a score runs as many evaluations of search as it has cases, so its count sets both.
`cargo xtask soak` runs the Rust tests in rounds, each with `BANDTABLE_PROP_CASES=4096` and `BANDTABLE_PROP_SEED` set to the
number of rounds before it times 2³³, so every round tries 4096 cases of every property (scaled, for one with its own count)
that no earlier round tried, and as many evaluations of search for each property with a score. It stops at the first failure
and prints the two variables that replay that round; the failure's message says whether a random case or the search found it,
and the shrunk case is saved to the crate's `tests/regressions/` as in any run. `cargo xtask soak` runs until a failure or
Ctrl-C; `cargo xtask soak --rounds N` stops after N rounds that pass. After each round that passes it prints its high
watermark, the highest round passed, and `cargo xtask soak --from N` goes on from round N, so a soak stopped by Ctrl-C or a
failure goes on without running a round twice (after a failure, start at the failed round again once its case is recorded).
A failure it finds is a bug, but not one to fix in the change that found it: it becomes a known failure. A property that has
one is in effect not searched by soak until it is fixed (see "The price" below). A property checked with `check_all!` walks
the same cases in every round: soak has nothing more to find there.

## Known failures

A failing case that will be fixed in another change is written down where the tests can see it, and not only in a plan.

- **The list.** `tests/known_failures/<property>.txt` in the property's crate, beside `tests/regressions/`: the draws of the
  case, then `#`, the plan file and the step that will fix it, and a few words, as in
  `1 1000 # plans/archive/synth-polish.md P.7: a tiny negative gain`. Take the draws from the line the failing run wrote to
  `tests/regressions/` (numbers separated by spaces, without the brackets and commas of the report), and delete that line
  there.
- **A known failure must still fail.** Every run replays the line. When it passes, the test fails and says to move the line
  to `tests/regressions/`, so a fix cannot land without its case becoming a regression test.
  - First look at the counterexample the failure prints. The draws mean what today's generator makes of them: if the case
    is no longer the one the line describes, the generator changed, nothing was fixed, and the failing case must be found
    again.
  - To finish a removal: move the line, delete the file in `tests/known_failures/` when its last line goes, lower
    `KNOWN_FAILURES`, run the tests once (the replay writes the case's `Debug` form in place of the plan reference), and
    commit the regression file.
- **The price.** While a property has a known failure, a failure among its random cases does not fail the run: the harness
  cannot tell a second bug from the first. The case is not shrunk and not recorded; its number and its draws go to the
  test's output, which is hidden for a passing test. `cargo nextest run -p <crate> --success-output final` shows it:
  look for "has a known failure". So fix known failures soon. A property checked with `check_all!` pays no such price: it
  lists every failing case of its domain, and any other fails the run.
- **The ratchet.** `cargo xtask check arch` counts the lines against `KNOWN_FAILURES` in `xtask/src/arch/known_failures.rs`
  and checks that each names a plan file that exists and a step. The fix that removes a line lowers the number, and the
  plan step that records a new one raises it. It cannot go up by accident, and it cannot stay up after a fix.

## What each part is held to

| Part | Invariants | Tests |
| :--- | :--- | :--- |
| `bandtable-proptest` | No dependency; deterministic `ChaCha8Rng`, shrinker, committed failure replay | Self-tests for RNG vectors, shrinking convergence, seed replay, the walk over every case, and the bench of planted bugs |
| `bandtable` | `#![no_std]` + `alloc`; `PatchId(0..16)`, validated `Synth::new`/`set_patch`/`set_reverb`, zero hot-path allocations | `no_allocation` integration test, dual-Nyquist FFT alias-spectrum tests, `VoicePool` model-based properties, golden audio fixtures |
| `bandtable-wasm` | Depends only on `bandtable`; the one crate with narrow `unsafe` C-ABI shims; `< 200 KiB` release budget | `cargo xtask check wasm` size budget, `web/src/audio/synth-engine.test.ts` running the real compiled module |
| `web/` | The package: no import outside `web/src/audio/` but the generated tables (and `testing/seeded.ts` in tests), no `document` or `window` in the worklet's files | `tsc`, `oxlint --type-aware`, `oxfmt`, Vitest and `seeded.ts` property tests |
| `tools/linters/` | The custom `project/*` `oxlint` rules; strict TS (`erasableSyntaxOnly`) | `tsc`, `oxlint`, and `node --test` valid and invalid cases (`cargo xtask check linters`) |
| `xtask/` | Plain Rust over `std::process` | Unit tests of argument parsing, the check order, codegen idempotence, the WASM budget and the known-failure ratchet |
