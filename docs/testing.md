# Testing

How code is made testable, where tests live, and which kinds of test are expected. Inference code has extra requirements
([probabilistic-models.md](probabilistic-models.md)).

## Everything is unit testable

- Design for testing:
  - Use pure functions over plain data.
  - Push I/O, clocks, randomness and the audio device to the edges, and pass them in as parameters (`&[u8]` or `impl Read`,
    `rng`, `sample_rate`).
  - Parsers take text or bytes, not file paths.
- Code that can only be tested end to end is a design bug.

## Where tests live

- Unit tests sit next to the code, in `#[cfg(test)] mod tests` in the same file.
- Tests that cross modules go in the crate's `tests/` directory.
- For inference code, also follow the ladder in [probabilistic-models.md](probabilistic-models.md).

## Property-based tests wherever a law can be stated

Use our own small harness, `mt-proptest`: a seeded generator, shrinking, and a failing-case file that is committed
([dependencies.md](dependencies.md)). Property-test:

- algebraic laws;
- round trips (import ∘ export, parse ∘ display);
- the invariants that constructors guarantee;
- "never panics on any input" for every parser;
- model-based tests for stateful code such as the synth's voice pool.

Example-based tests come on top of these, to pin down specific musical facts.

- **Strategies** (`Arbitrary` implementations) live next to the type they generate, behind
  `#[cfg(any(test, feature = "testing"))]`, so other crates' tests can reuse them.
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
  more than 2²⁰ cases, and ignores `MT_PROP_SEED` and `MT_PROP_CASES`. Use it where the domain is under the cap and the
  whole walk takes about a second or less in a debug build; a larger or slower one stays sampled. Regression lines and
  known failures are replayed first, as with `check!`, and a known failure is exact here: the walk skips the listed cases
  and fails on any other.
- **A property can climb a score.** A property that returns `mt_proptest::Scored { score, verdict }` in place of a `bool`,
  `()` or `Result` gets, after its random cases, as many evaluations of search: mutants of the best case so far (a draw
  moved by 1, 2, 4 … steps, set to an edge, redrawn, the draws after it redrawn, a list element repeated or deleted), in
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

## Web

Pure TS logic (piano-roll geometry, for example) is tested with Vitest. Canvas drawing is a thin layer on top of it.

- Property tests in `web/` use `src/testing/seeded.ts` (a seeded generator and `check`), because `fast-check` is not approved.
  Every law of the pure modules gets one: geometry round trips, pixel snapping, the scheduling window, URL state.

## End to end

`web/e2e/` holds Playwright tests of the real page in a real browser, run by `cargo xtask e2e`
([build-and-check.md](build-and-check.md)). They test what no unit test can see:

- the AudioWorklet instantiating the real WASM module, and sound coming out (the level meter's reading);
- the playhead following the audio clock;
- the canvas's pixels at real device pixel ratios;
- the controls, downloads, deep links and error paths;
- that every score shown has its attribution (docs/data.md).

Rules:

- **Only our own CC0 fixtures**, never `data/`. `xtask/src/e2e/scores.rs` assembles the scores directory, and generates any
  larger piece a test needs.
- **The page publishes its state for tests** as `data-*` attributes on `#roll` (`data-score`, `data-position`, `data-state`,
  `data-loop`, …) and the level meter's `data-level`. Tests read those, never the page's internals.
- **No fixed sleeps to wait for state.** Use `expect.poll` or a web-first assertion. A short wait is allowed only to show that
  something does *not* change.
- **Downloads and links.** A download test clicks the link (the browser's `download` event, the file name) and reads the bytes
  with `page.request`, since a file's signature (`MThd`, `RIFF`) is what proves it is the right kind. A deep-link test opens a
  page with a fragment and reads the published state; the page writes its address with `replaceState`, and a test checks that
  history does not grow.
- **Random walks.** `e2e/explore.spec.ts` plays a seeded random sequence of UI actions (`src/testing/explore.ts` plans it, so
  the plan is unit tested) and polls the page's invariants after each: no page error, a playhead inside the piece, the Play
  button's label agreeing with the transport, a loop inside the piece, a title and attribution shown, and a silent meter when
  stopped or when every voice is muted. A failure prints its seed and the actions so far. A fixed set of seeds runs in
  `cargo xtask e2e`; `MT_E2E_SEEDS` (`7`, `1-30`, `7,12,20-25`) chooses others, and a single seed reproduces a failure. A new
  invariant is worth adding when a bug is found this way: it should fail a seed first.
- **A test fails on any page error, console error or failed request** it does not expect (`watchProblems` in `e2e/player.ts`).
- **Tests run in parallel**, on half the machine's cores, in any order (`fullyParallel`). Each has its own browser context and
  the server only reads, so a test must never depend on another's state. When a failure looks like contention, set `workers`
  to `1` in `web/playwright.config.ts` and run `cargo xtask e2e` again.
- Listening is not automated: a step that changes the sound still lists a check by ear for a person.

## Test speed

The Rust tests take about four seconds once built: `cargo nextest run --workspace --all-features`, which is the `test`
step of `cargo xtask check` ([plans/archive/test-speed.md](../plans/archive/test-speed.md) brought them from 189 s to about
ten under `cargo test`; [plans/property-search.md](../plans/property-search.md), G.0, measured 9.81 s against 6.76 s under
nextest, G.2 10.88 s before its edge draws and 12.22 s after, G.3 11.84 s before its walks of whole domains and 12.86 s
after, and G.4 brought them to 4.07 s with its search, by making the code under test cheaper). What keeps them there:

- **`cargo-nextest` runs the tests**, each in a process of its own, as many at once as the machine has cores; `cargo test`
  runs one test binary after another. No test shares state with another, so both give the same results, and
  `cargo test` still works for one test or an `--ignored` one. nextest runs no doc-tests (see "Doc-tests are off" below).
- **The crates whose tests do heavy work are optimized in the dev profile** (`opt-level = 3`, in the root `Cargo.toml`):
  `mt-synth`, `rustfft` and `libm`, because the synth's tests render seconds of audio and build wavetables by FFT (at
  `opt-level = 0` they took three minutes, and `libm`'s `pow` alone was half of building a table); and `mt-core`, `mt-io`,
  `mt-corpus` and `mt-playback`, whose tests parse the whole manifest and render pieces (3.90 s against 4.27 s, with a
  rebuild after an edit of `mt-core` as fast either way). Optimization does not change a float result in Rust, and debug
  assertions and overflow checks stay on. The price: a debugger shows fewer of their variables.
- **Profile before cutting anything.** When the run grows, find where the time goes and make that cheaper, not the
  coverage smaller. On Linux (including WSL2), `perf` (`linux-tools-generic`, run as root) on a test binary built with
  `RUSTFLAGS="-C force-frame-pointers=yes"` into a separate target directory gives whole call stacks with
  `perf record --call-graph fp`; DWARF stacks come out cut short. G.4 found this way that a family build rebuilt the tables
  already in use, that a loudness bisection measured 24 points where 6 decide it, and that the arch check waited on one
  file read at a time. Keep a change to the synth's tables bit for bit when it is only meant to be faster: a hash of every
  sample and gain of every kernel and family, before and after, shows it.
- **Property cases run in parallel.** `mt-proptest` runs a property's random cases on as many threads as the machine can run
  at once (`std::thread::available_parallelism`, which honors CPU limits on CI runners and containers). Each case's seed
  depends only on its number, and the runner reports the lowest failing case, so the result is the same as on one thread.
  Generators and properties are therefore `Sync`. `MT_PROP_THREADS=1` runs the cases on the test's own thread, for a debugger.
- **Shared fixtures are built once per test, not once per case.** A property that needs wavetables or another immutable fixture
  builds it before `check!` and borrows it inside.
- **A slow loop over independent checks is split into one test per item**, so the harness runs them in parallel (the wave
  families in `alias_spectrum.rs`).
- **Doc-tests are off.** No crate has a doc example, and nextest runs none. Each library's `[lib]` sets `doctest = false`, so
  that a plain `cargo test` does not build nine empty doc-test crates either. A crate that gets its first doc example deletes
  that setting, and the same change adds `cargo test --doc` as a step of `cargo xtask check`: without it nothing would
  compile or run the example.
- **No test lowers its case count in a debug build.** If a property is too slow to run its full count, make the code under test
  faster, or optimize its crate in the dev profile.

**A property runs 256 random cases unless it sets its own count; `cargo xtask soak` looks further.**
`check!(name, generator, property, cases = N)` runs N in place of 256, and `MT_PROP_CASES` scales N in the same proportion
(`N × MT_PROP_CASES / 256`), so soak still gives every property the same share. A property may run fewer cases only when
something else covers what the dropped cases did (its domain walked whole, the edges drawn, a score climbed), the test says
which, and the change records the count before and after and the measurement that shows nothing is lost; never only to save
time. A property with a score runs as many evaluations of search as it has cases, so its count sets both. `cargo xtask soak`
runs the Rust tests in rounds, each with `MT_PROP_CASES=4096` and `MT_PROP_SEED` set to the number of rounds before it times
2³³, so every round tries 4096 cases of every property (scaled, for one with its own count) that no earlier round tried, and as
many evaluations of search for each property with a score. It stops at the first failure and prints the two variables that
replay that round; the failure's message says whether a random case or the search found it, and the shrunk case is saved to the
crate's `tests/regressions/` as in any run. `cargo xtask soak` runs until a failure or Ctrl-C; `cargo xtask soak --rounds N`
stops after N rounds that pass. After each round that passes it prints its high watermark, the highest round passed, and
`cargo xtask soak --from N` goes on from round N, so a soak stopped by Ctrl-C or a failure goes on without running a round
twice (after a failure, start at the failed round again once its case is recorded). A failure it finds is a bug, but not one to
fix in the change that found it: it becomes a known failure. A property that has one is in effect not searched by soak until it
is fixed (see "The price" below). A property checked with `check_all!` walks the same cases in every round: soak has nothing
more to find there.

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

## Module verification matrix

Every crate and subsystem is isolated behind pure facades, unidirectional DAG edges (`cargo xtask check arch`, zero
allowlists), and total boundary constructors so each module can be verified and formally proven independently:

| Module | Isolation & construction invariants | Verification & proof suites |
| :--- | :--- | :--- |
| `mt-proptest` | Dependency-free leaf; deterministic `ChaCha8Rng`, shrinker, committed failure replay | Self-tests for RNG vectors, shrinking convergence, seed replay, and the walk over every case |
| `mt-core` | Dependency-free IR leaf; exact `Rational` (`i64`), `Tpc` + `Octave` + `PitchClass(0..12)`, `Harmony` ADTs, validated `ScoreBuilder` + `Measure` timelines | `mt-proptest` algebraic group/order laws, `unfold`/`bar_position`/`sounding_notes` conservation and overflow proofs, `tests/score_ir.rs` |
| `mt-theory` | Depends only on `mt-core`; pure Roman numeral realization over `Key` and `Harmony` | `tests/roman.rs` + DCML 113,822-chord oracle agreement on `chord_tones`, `added_tones`, `root`, and `bass_note` |
| `mt-io` | Depends only on `mt-core`; total byte parsers (`kern`, `musicxml`, `midi`, `dcml`, `tsv`), encapsulated parser state, `NotEncoded` gaps | Round-trip + never-panics `mt-proptest` suites, `fuzz/` targets, fixture tests, and the training corpus check (`mt-cli check --manifest`: every piece of a `train` source `ok` or excluded) |
| `mt-corpus` | Depends on `mt-core` + `mt-io`; private-field manifest entries, `ManifestDraft` cross-table/uniqueness/per-file `may_use` sealing | `mt-proptest` constructor/idempotence proofs, `tests/committed_manifest.rs` full canonical-table check, `inventory` & `fetch` tests |
| `mt-synth` | `#![no_std]` + `alloc` DSP leaf; `PatchId(0..16)`, validated `Synth::new`/`set_patch`/`set_reverb`, zero hot-path allocations | `no_allocation` integration test, dual-Nyquist FFT alias-spectrum tests, `VoicePool` model-based `mt-proptest`, golden audio fixtures |
| `mt-synth-wasm` | Depends only on `mt-synth`; sole crate permitted narrow `unsafe` C-ABI shims; `< 200 KiB` release budget | `cargo xtask check wasm` size budget + `web/src/audio/synth-engine.test.ts` running the real compiled WASM module |
| `mt-playback` | Depends on `mt-core` + `mt-synth` (`mt-io` dev-only); private `PlaybackNote` & validated `PatchEdit`, shared 24-voice synth config | `mt-proptest` pan/ordering/key-uniqueness laws, `render_roll` determinism and sound-override tests |
| `mt-server` | Boundary owner (`axum`, `tokio`, `serde`, `ts-rs`); pure socket-free `routes::handle`, `127.0.0.1` bind, `Host`/size/attribution checks | Pure HTTP route, query, `sound=` decoder, and attribution tests without sockets; `cargo xtask check codegen` wire parity |
| `mt-cli` | Top-level CLI; zero dependency on `mt-server`; strict hand-parsed args and `ManifestDraft`-validated `ingest` / `check` | Arg parsing, report, render/midi, and in-memory fetcher ingest unit tests; ignored full-corpus `every_piece_of_a_train_source_is_ok` |
| `web/` | Thin TS shell; `dom/ui.utils.ts` owns all `createElement`, AudioWorklet globals banned, `assert.ts` purity, files `<= 328` LoC | `tsc`, `oxlint --type-aware`, `oxfmt`, `html-validate`, `stylelint`, 132 Vitest + `seeded.ts` property tests, 61 Playwright E2E specs |
| `tools/linters/` | Custom `project/*` `oxlint` and `strict-html/*` `html-validate` plugins; strict TS (`erasableSyntaxOnly`) | `tsc`, `oxlint`, and 36 `node --test` valid/invalid rule tests (`cargo xtask check linters`) |
| `xtask/` | Pure-Rust orchestrator + compile-time declarative CI spec (`default = ["codegen"]`; non-codegen CI uses `--no-default-features`) | 38 unit tests covering DAG, facades, file/depth caps, CI safety/sync, `AGENTS.md` LF/budget, codegen idempotence, and WASM budget |
| `review-loop` | Standard-library-only Python 3.12+ under `.agents/skills/review-loop/scripts/` | `ruff`, `basedpyright strict`, and host-isolated `unittest` suite (`cargo xtask check python`) |
