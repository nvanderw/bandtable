# Testing

How code is made testable, where tests live, and which kinds of test are expected. Inference code has extra requirements ([probabilistic-models.md](probabilistic-models.md)).

## Everything is unit testable

- Design for testing:
  - Use pure functions over plain data.
  - Push I/O, clocks, randomness and the audio device to the edges, and pass them in as parameters (`&[u8]` or `impl Read`, `rng`, `sample_rate`).
  - Parsers take text or bytes, not file paths.
- Code that can only be tested end to end is a design bug.

## Where tests live

- Unit tests sit next to the code, in `#[cfg(test)] mod tests` in the same file.
- Tests that cross modules go in the crate's `tests/` directory.
- For inference code, also follow the ladder in [probabilistic-models.md](probabilistic-models.md).

## Property-based tests wherever a law can be stated

Use our own small harness, `mt-proptest`: a seeded generator, shrinking, and a failing-case file that is committed ([dependencies.md](dependencies.md)). Property-test:

- algebraic laws;
- round trips (import ∘ export, parse ∘ display);
- the invariants that constructors guarantee;
- "never panics on any input" for every parser;
- model-based tests for stateful code such as the synth's voice pool.

Example-based tests come on top of these, to pin down specific musical facts.

- **Strategies** (`Arbitrary` implementations) live next to the type they generate, behind `#[cfg(any(test, feature = "testing"))]`, so other crates' tests can reuse them.
- **Commit the harness's regression files** (the shrunk failing cases). They should keep running forever.

## Tests are deterministic and platform independent

- No wall clock and no network.
- No dependence on the order of a directory listing: sort it.
- No hard-coded path separators.

## Web

Pure TS logic (piano-roll geometry, for example) is tested with Vitest. Canvas drawing is a thin layer on top of it.
