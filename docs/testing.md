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
  `cargo xtask e2e`; `MT_E2E_SEEDS` (`7`, `1-30`, `7,12,20-25`) chooses others, and a single seed reproduces a failure (under
  WSL2 add `WSLENV=MT_E2E_SEEDS/u`, so the variable reaches the Windows side). A new invariant is worth adding when a bug is
  found this way: it should fail a seed first.
- **A test fails on any page error, console error or failed request** it does not expect (`watchProblems` in `e2e/player.ts`).
- Listening is not automated: a step that changes the sound still lists a check by ear for a person.
