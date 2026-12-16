# Property search

> **Parent:** [plans/README.md](README.md) · **Index:** [plans/README.md](README.md)
> **Status:** In progress (step G.5; G.0, G.9, G.1, G.8, G.2, G.3 and G.4 are done) · **Last updated:** 2026-12-15

`bandtable-proptest` finds failures by drawing random cases: 256 per property in every run, and 4096 more per round of
`cargo xtask soak`. This plan replaces "more random cases" with searches that look where bugs are: at the edges of ranges,
over the whole of a small domain, uphill on a number the property measures, and along code paths a fuzzer has not yet
seen.

**Where it began.** The plan was written in the music-synthesis repository, where the synth and the harness lived until
2026-12-15 ([its copy](https://github.com/nvanderw/music-synthesis/blob/main/plans/property-search.md)). That copy keeps the
full record of the finished steps, with their measurements, and the steps about that repository's own crates: G.12 (Kani),
the `score_round_trip` target of G.7 and the mutation runs of G.11 on its music crates. This copy holds the harness's and
the synth's part: G.5, G.6, G.10, and the rest of G.7 and G.11. Its git history reaches back to the first version.

## What is done

- **G.0, a bench of planted bugs** (`crates/bandtable-proptest/tests/planted_bugs.rs`; its table is printed by
  `cargo test -p bandtable-proptest --test planted_bugs -- --ignored --nocapture`): a corner, an edge, a threshold and an
  order bug, each held to its description by a test that always runs.
- **G.9, `cargo-nextest`** runs the tests, in `cargo xtask check` and in every round of `cargo xtask soak`.
- **G.1, a shrinker that deletes list elements**: `Source::vec_of` records each element's span. The planted order bug
  shrinks to its three commands at 29 seeds of 29 (before, at 1), and a regression line keeps its case's `Debug` form.
- **G.8, a list of known failures that can only shrink**: `tests/known_failures/`, held by `cargo xtask check arch`.
- **G.2, edge-biased draws**: one draw in eight at an end of its range.
- **G.3, every case of a small domain**: `check_all!`.
- **G.4, climbing a score**: a property may return `Scored`, and gets as many evaluations of search as random cases. The
  planted threshold bug is found at 255 seeds of 256 in 512 evaluations (before: none in 4096).

[docs/testing.md](../docs/testing.md) describes all of it as it is used today.

## Findings in the harness

1. **The encoding of draws is a compatibility surface.** A regression line replays through today's generator. Changing how a
   generator draws turns every committed line into a different case that most likely passes; since G.1 the line's comment
   is rewritten when that happens, so it shows in `git status`. Every step below keeps the draws of `Source` as they are and
   adds knowledge beside them.
2. **A search needs a slope.** Climbing a score helps where the score changes from case to case (a decibel figure, a peak, a
   gain). "A voice is still held" is yes or no, so the stuck note gets no help from a score; it needs coverage (G.7) or a
   denser generator (G.6).
3. **The properties are out of a fuzz crate's reach.** They live in `#[cfg(test)]` modules and in `tests/*.rs`. A property
   can be fuzzed only if its generator and its check are exported behind the crate's `testing` feature.

## Laws every step keeps

- **Determinism.** A property fails on every machine or on none, whatever the thread count. Any search is seeded from the
  property's name, and its batch sizes are constants, never the number of threads.
- **Regression lines keep their meaning.** No step changes what a sequence of draws generates (finding 1).
- **The tests get no slower.** Each step measures the whole Rust test run before and after (the median of five runs of
  `cargo nextest run --workspace --all-features`) and records both here. Deeper searching belongs to `cargo xtask soak`.
- **No new dependency and no `unsafe`.** `bandtable-proptest` stays a leaf with at most nine files of under 350 lines. A tool
  that checks our code (`cargo-mutants`) is linked into nothing.
- **A failure found on the way does not stop the plan.** It goes on the list of known failures with the plan step that will
  fix it, and the step that found it lands.

## The order

G.5, G.10, G.6, G.7, G.11. The numbers are kept because other plans and the music-synthesis copy cite them.

## G.5 Labels

- [ ] The report of G.4 can carry labels ("a voice was stolen", "a mode changed while a note was held"). The harness counts
      them per property and prints the shares when `BANDTABLE_PROP_STATS` is set.
- [ ] A property may require a label in a minimum share of its cases, and fails with the measured share if the generator
      does not reach it.
- [ ] The three stuck-note properties and the voice-pool model get labels, and the shares are recorded here: they say what
      G.6 has to make more frequent.

## G.6 A simulator of the synth's control surface

Today's scenario schedules every note before the first sample, renders in blocks of 128 and edits only patches. A host
does more: it schedules inside a moving window, stops, seeks, loops, and changes the reverb, the effects and the kernel.

- [ ] One command type over the public surface of `Synth`: `schedule` and `schedule_pair` at any time (also late, and into a
      full queue), `clear`, `set_patch`, `set_reverb`, `set_effects`, `set_kernel`, `finish_builds` (or not, so that tables
      are still building while notes play), and `render` of a drawn length.
- [ ] Invariants after **every** render, not only at the end: the output is finite and within the limiter's ceiling, no more
      voices sound than exist, and every held voice belongs to a note the reference model still counts as sounding. At the
      end: silence and no held voice, as today.
- [ ] Swarm testing (Groce et al., ISSTA 2012): each case first draws which kinds of command, which presets and which
      settings it may use, so that some cases are dense in one interaction.
- [ ] `check_all!` over every sequence of up to four commands from a small alphabet (one patch, two keys, mono and poly). The
      first cause of the stuck note needed three commands.
- [ ] The same commands rendered in other block lengths give the same samples, bit for bit (the law of G.10, here over the
      whole control surface). A state that still leaks across a block boundary is fixed here or put on the list of known
      failures.
- [ ] The first cause of synth-polish P.1 ([archive/synth-polish.md](archive/synth-polish.md)), put back in a scratch build,
      is found by each of the three; the cases needed are recorded.

The TypeScript path (`player.ts` and `schedule.ts` over the real WASM in a browser) is left to a host's browser tests.

## G.7 libFuzzer over choice sequences

- [ ] `Source::from_bytes`: a draw reads the fewest bytes that cover its bound, so a small change of bytes is a small change
      of the case. The trace still records the values.
- [ ] The simulator's generator and check move behind `bandtable`'s `testing` feature, and a `fuzz/` crate of this repository
      gets a `synth_scenario` target (depending on `bandtable-proptest` and `bandtable`, both ours; libFuzzer through
      `cargo-fuzz`, which needs the owner's approval here).
- [ ] A crash prints its choice sequence as a regression line. The fix starts by adding that line to the property's file in
      `tests/regressions/` and seeing `cargo test` fail on it.
- [ ] Measured against soak on the bench's order bug, built as a target: executions per second and time to the failure,
      with and without `-use_value_profile=1`.

## G.10 The samples do not depend on the block length

A law of the synth (the owner's decision, 2026-12-06). One test holds it today for notes alone
(`the_result_does_not_depend_on_how_the_blocks_are_cut`). `render` cuts each call into segments of at most 128 frames that
start where the call starts, not on a grid of frames, so whatever happens once per segment or once per call depends on the
cut. Read from the code (not yet seen in a failing run), that is:

| State | Where | Why the cut matters |
| :--- | :--- | :--- |
| Gain and pan smoothing | `Smoothed::advance`, `Rack::mix_into` | Moves a share of the *remaining* distance per segment: two segments of 64 frames end elsewhere than one of 128. The ramp inside a segment is summed from a step of its own |
| Table building | `KernelSwitch::advance_build` | `BUILD_ROWS_PER_RENDER` rows per call of `render`, for a switch of kernel and for a wave family a patch asks for |
| End of the kernel crossfade | `KernelSwitch::advance_fade` | The tables are swapped at the end of the segment in which the fade completes |
| Table choice of a voice | `follow_band` | Once per segment, from a pitch reach that changes per sample during a glide |
| Level feeds | `Movers::refresh_feeds` | Once per segment, from amounts that glide; it decides when an edited voice ends |
| Chorus idle skip | `Chorus::needed` | Counts quiet time by segment lengths, and its LFO stands still while skipped |
| Delay idle skip | `Rack`, `needed` and `settle` | Decided once per segment; a running delay gives tiny echoes where a skipped one gives zeros |

The reverb, the limiter, the per-sample glides, the LFOs, the envelopes, the drift and the cutting at event frames were read
and show no dependence.

- [ ] Every update at control rate is tied to a count of frames, as the pitch update already is (`PITCH_PERIOD_MASK`), and
      not to the start of a segment (the owner's choice, over doing them every sample). The chorus and the delay count
      their idle state per sample.
- [ ] Smoothing is a ramp counted in frames, computed from state that is carried across segments: the same gain at the
      same frame however the frames are cut.
- [ ] Table building advances by frames rendered, and the crossfade starts and ends at frames that the cut does not move. A
      call of 128 frames still builds no more rows than today, so the cost of one audio callback keeps its bound.
- [ ] The property, with a small generator of its own (notes, `set_patch`, `set_kernel`, and drawn block lengths): rendered
      whole and rendered in pieces, the samples are the same bit for bit. Each row of the table above has a case that
      failed before its fix. G.6 repeats the check over the whole control surface.
- [ ] docs/synth.md states the law beside "Rendering is deterministic", and its paragraphs that describe updates "once per
      segment" are rewritten. Golden audio that changes is recorded again, and the change is listed for the owner's ear.

## G.11 `cargo-mutants`

The owner's decision (2026-12-06). Mutation testing does not search inputs: it breaks the code and checks that a property
notices, so it measures how strong the properties are.

- [ ] Run on `bandtable-proptest` first, then `bandtable` as far as the time allows (a rebuild and a test run per mutant),
      under WSL2.
- [ ] Run on the tool's own copy of the tree, never `--in-place`, and with nextest as the test tool: every caught mutant
      makes a property fail, and a failing property shrinks its case and writes a regression line, which must not land
      in the repository. In `bandtable` a caught mutant can cost a full shrink.
- [ ] The table goes here: mutants per crate, caught, missed, timed out. Each missed mutant is sorted into "equivalent
      code", "a property is missing" (the property is written), or "a known gap" with its reason.
- [ ] The install command and how to run it go in docs/testing.md. It is not a step of `cargo xtask check`.

## Out of scope

- `web/src/testing/seeded.ts` keeps its simple generator. Edge bias or a score is ported there only when a bug in `web/`
  calls for it.
- Miri: the only `unsafe` is the FFI of `bandtable-wasm` and one test allocator, which the WASM tests already run.
- A scheduled soak in CI stays dropped, as decided in archive/test-speed.md.

## Read from the code, not yet measured

- **No cases-to-failure number exists yet** for G.5 to G.7; every "finds it sooner" in this plan is a prediction that
  becomes a column of the bench.
- **Whether `-use_value_profile=1` helps** on choice sequences is not known; G.7 measures it.
- **The shrinker accepts any failure**, not only the one it started from, so a shrunk case can show a different bug. Not
  changed by this plan; a step that meets it records it here.
- `bandtable` has no `testing` feature yet, so G.7 adds it; `Synth::set_kernel` and `Synth::finish_builds` are public, so
  both are commands of G.6.

## Acceptance

- [ ] The bench table shows, per class of planted bug, the cases to failure before and after each step, and the shrunk sizes.
- [ ] One soak round with every step in place finds what round 1 found, in fewer evaluations; the count is recorded.
- [ ] The whole Rust test run, as the median of five runs on the reference machine, is no slower than before G.5.
- [ ] The list of known failures is empty, or each of its lines names an open step of a plan.
- [ ] docs/testing.md describes labels, the simulator and the fuzz target, and when to use which.
