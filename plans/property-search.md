# Property search

> **Parent:** [plans/README.md](README.md) (side track) · **Index:** [plans/README.md](README.md)
> **Status:** Not started (findings recorded; eight open questions wait for the owner) · **Last updated:** 2026-12-06

`mt-proptest` finds failures by drawing uniform random cases: 256 per property in every run, and 4096 more per round of
`cargo xtask soak`. This plan replaces "more random cases" with searches that look where bugs are: at the edges of ranges,
over the whole of a small domain, uphill on a number the property measures, and along code paths a fuzzer has not yet
seen. It also repairs the shrinker, which today cannot reduce the failures the search already finds.

## What exists today

- **131 `check!` call sites in 69 files.** A generator is `Fn(&mut Source) -> T`; every draw is a bounded integer and the
  list of draws (the choice sequence) is all the harness records. Case `i` of a property is seeded with the hash of its
  name plus `MT_PROP_SEED` plus `i`, and cases run in parallel with the same result as on one thread.
- **Every draw is uniform.** `Source::below(bound)` gives each value the same chance; nothing favors 0, the top of a range,
  an empty list or a full one.
- **The shrinker** (`shrink.rs`) deletes chunks of 8, 4, 2 and 1 draws and lowers single draws, starting again from the first
  candidate after every success, within 4096 replays.
- **Six committed regression files** hold choice sequences, replayed before the random cases.
- **Six fuzz targets** (`fuzz/`, libFuzzer, nightly under WSL) feed raw bytes to the parsers. No property is fuzzed, and
  nothing stateful is: the synth, the voice pool and the event queue are reached only by random cases.
- **Model-based tests** exist for the voice pool and the mono stack, and `tests/no_stuck_notes.rs` plays random notes and
  edits and listens for what remains. `web/` has its own seeded generator and random walks of the page
  ([docs/testing.md](../docs/testing.md)).

## What the three soak failures say

Round 1 of `cargo xtask soak` found three failures that 256 cases never reach
([archive/test-speed.md](archive/test-speed.md), T.7). Each one points at a different weakness.

| Failure ([synth-polish.md](synth-polish.md)) | Size of the input space | Why random cases miss it | What finds it |
| :--- | :--- | :--- | :--- |
| P.7 `unison_gains`: a negative gain at 2 copies, spread 1.0 | 7 × 1001 = 7,007 values | One failing corner: a 1 in 7,007 draw, so a 3.6 % chance in 256 cases | G.3 tries all 7,007; G.2 draws the corner often |
| P.6 `reverb_any_settings_decay`: the tail falls 60 dB where 120 dB is expected | 256⁶ ≈ 2.8 × 10¹⁴ | A narrow region, but the property computes a decibel figure that worsens steadily toward it | G.4 climbs that figure |
| P.1 `no_stuck_notes_with_edits`, case 2716: 19 notes, 5 edits | 137 draws | A rare order of events; and once found, the shrinker could not reduce it | G.1 makes it readable; G.6 and G.7 reach such orders sooner |

## Findings in the harness

1. **The shrinker cannot delete an element of a list.** `vec_of` draws the length first and then the elements. A note in
   `no_stuck_notes.rs` is 6 draws and an edit is 4; the note list starts at draw 2 and the edit list at an odd index, so no
   chunk of 8, 4, 2 or 1 draws ever covers exactly one element. And the length draw is untouched by a deletion, so the
   generator still reads 19 notes: the later draws shift, every later element changes meaning, and the last one is read as
   zeros. Lowering the length draw drops the *last* elements only, and the draws they used are then read as the next list.
   So a failing scenario keeps nearly all of its notes and edits, which is what "ran out of budget at that size" in
   synth-polish P.1 was. The reducer of Hypothesis solves this by knowing where each drawn value starts and ends
   (MacIver & Donaldson, "Test-case reduction via test-case generation", ECOOP 2020).
2. **A success restarts the shrinker.** After each accepted candidate it rebuilds the candidate list and begins at the largest
   chunk again. A case of the stuck-note property renders up to ten seconds of audio, so the budget goes on replays of
   candidates that already failed to help.
3. **The encoding of draws is a compatibility surface.** A regression line replays through today's generator. Changing how a
   generator draws (for example, a list drawn with a "one more?" flag before each element, as Hypothesis does) turns every
   committed line into a different case that most likely passes, and nothing reports it. Every step below keeps the draws of
   `Source` as they are and adds knowledge beside them. The same hazard exists already when someone edits a generator.
4. **The properties are out of the fuzz crate's reach.** They live in `#[cfg(test)]` modules and in `tests/*.rs`, and `fuzz/`
   is a separate crate. A property can be fuzzed only if its generator and its check are exported behind the crate's
   `testing` feature, the place docs/testing.md already gives to strategies.
5. **A search needs a slope.** Climbing a score helps where the score changes from case to case (a decibel figure, a peak, a
   gain). "A voice is still held" is yes or no, so the stuck note gets no help from a score; it needs coverage (G.7) or a
   denser generator (G.6).

## Techniques considered

| Technique | Verdict | Reason |
| :--- | :--- | :--- |
| Structure-aware shrinking | **G.1** | Finding 1; and synth-polish P.1 waits for a readable case |
| Edge-biased draws | **G.2** | A few lines; the corner class of bug (P.7) |
| Bounded-exhaustive enumeration (SmallCheck: Runciman et al. 2008) | **G.3** | Small domains get a proof, not a sample; many theory laws live in small domains |
| Targeted property testing (Löscher & Sagonas, ISSTA 2017; `target()` in Hypothesis) | **G.4** | The numeric-threshold class (P.6); in-house and deterministic |
| Labels and required coverage (`cover` in QuickCheck) | **G.5** | Tells whether a generator reaches the states a property is about |
| A simulator of the synth's control surface, with swarm testing (Groce et al., ISSTA 2012) | **G.6** | Deterministic simulation testing scaled to our case: one seed fixes the whole schedule |
| Coverage-guided fuzzing of generators (Zest: Padhye et al., ISSTA 2019; HypoFuzz) | **G.7** | libFuzzer mutates the choice sequence, so every input is a valid scenario; it is already approved for `fuzz/` |
| Our own coverage feedback inside the test binaries | Not planned | Needs compiler instrumentation and `unsafe` callbacks in `mt-proptest`; decide after G.7 shows what coverage buys |
| Concolic or symbolic execution (KLEE-style) | No | No maintained tool for Rust; solvers handle floating-point DSP badly; libFuzzer's comparison feedback (`-use_value_profile=1`) gives parsers most of the benefit |
| Bounded model checking (Kani) | Not planned | A real proof tool for `Rational` overflow and the like, but a new tool that needs the owner's approval; G.3 covers the small domains first |
| Mutation testing (`cargo-mutants`) | Open question | Does not search inputs: it breaks the code and checks that a property notices. A one-off measurement of how strong the properties are; a new tool |
| Deterministic simulation of a concurrent system (FoundationDB, TigerBeetle) | No | The core has no threads or clocks to simulate: the synth is a pure function of its calls, and `mt_server::routes::handle` is socket-free. The orders that matter are orders of calls, which G.6 generates |

## Laws every step keeps

- **Determinism.** A property fails on every machine or on none, whatever the thread count. Any search is seeded from the
  property's name, and its batch sizes are constants, never the number of threads.
- **Regression lines keep their meaning.** No step changes what a sequence of draws generates (finding 3).
- **The run stays near ten seconds.** Each step measures `cargo test --workspace --all-features` before and after, as
  archive/test-speed.md did. Deeper searching belongs to `cargo xtask soak`.
- **No new dependency and no `unsafe`** ([docs/dependencies.md](../docs/dependencies.md)). `mt-proptest` stays a leaf with at
  most nine files of under 350 lines; it has five beside `lib.rs` today, and the steps add about three.

## G.0 A bench of planted bugs

Without a measurement, "searches better" is an opinion. The three real failures will be fixed by synth-polish, so the bench
is built from bugs planted in the harness's own tests, one per class.

- [ ] Three planted properties in `mt-proptest`'s tests: a **corner** (fails at one corner of a 7 × 1001 grid), a **threshold**
      (a smooth score over six byte draws that fails in a region of about one case in 10⁵), and an **order** (a list of
      up to 30 commands that fails only when three given commands occur in order, with other elements between).
- [ ] For each, over 32 seed offsets: the cases to the first failure (or "none in 4096") and the length of the shrunk
      sequence. The table goes in this plan as the baseline, and each later step adds its column.
- [ ] The same two numbers for the three real failures while they are still open, replayed with
      `MT_PROP_SEED=0 MT_PROP_CASES=4096`.

## G.1 A shrinker that knows where the elements are

First, because synth-polish P.1 has a failure nobody can read.

- [ ] `Source` records, beside the trace, the span of draws of each element that `vec_of` generates and the index of the
      list's length draw. The draws themselves do not change.
- [ ] A shrink pass deletes one element: its span is removed and its list's length draw is lowered by one, in one candidate.
      It runs before the chunk deletions, on the longest lists first.
- [ ] A pass carries on from where it succeeded and does not start again at the first candidate (finding 2).
- [ ] The planted order bug shrinks to exactly its three commands at all 32 seeds; the bench records the replays spent.
- [ ] Case 2716 of `no_stuck_notes_with_edits` (if still open) is shrunk again, and its size before and after is recorded
      here and in synth-polish P.1.
- [ ] A regression line records the `Debug` form of its case as a comment, and a replay whose case no longer prints the
      same fails with "the generator changed" (finding 3). Open question 5: this also fires when a type's `Debug` changes.

## G.2 Edge-biased draws

- [ ] In random mode `Source::below` returns 0 or `bound − 1` in one draw of eight, and `i64_in` also favors 0 and ±1 when
      they are in range. The trace records only the value, so replay and shrinking are unchanged.
- [ ] The planted corner bug is found within 256 cases at all 32 seeds.
- [ ] Every property now sees other cases. The full run and one soak round are triaged **before** this lands: each new
      failure is fixed or, with the owner, recorded in a plan. P.7 is expected to fail and is fixed first (open question 2).
- [ ] Run time measured: lists are empty or full more often, and a full list of 120 edits is the slowest case there is.

## G.3 All the cases of a small domain

- [ ] An enumerating mode of `Source`: a depth-first walk of the tree of draws, in which each leaf is one case and the next
      leaf raises the last draw that is below its bound. It visits every case once, smallest first.
- [ ] `check_all!(name, generator, property)` runs every case. It fails if the domain has more cases than a cap (2²⁰ to
      start with) or contains an unbounded draw (`any_u64`): a check that says "all" must not sample.
- [ ] The 131 call sites are audited. A property whose domain is under the cap becomes `check_all!`: `unison_gains` (7,007
      cases) and `unison_positions` (6 cases, drawn 256 times today) for certain; the `Tpc`, interval and Roman-numeral
      laws wherever their generator's ranges allow it. The list goes here.
- [ ] The run time of the converted properties is measured; the cap is set from it.

The same mode will later give the brute-force oracle that [docs/probabilistic-models.md](../docs/probabilistic-models.md)
asks for on toy models. Nothing is built for that here.

## G.4 Climbing a score

- [ ] A property may return a report that carries a score to maximize beside its verdict. Properties that return `bool`,
      `()` or a `Result` run exactly as today.
- [ ] After its random cases, a property with scores gets as many evaluations again of search: fixed batches of mutants of
      the best few cases, evaluated in parallel, the winner chosen by score and then by lowest number. The mutations: move a
      draw by one, set it to an edge, redraw it, redraw everything after it, and duplicate or delete an element (the spans
      of G.1). `Source` records the bound of each draw so that a mutant stays in range. Starting values, to be tuned on
      the bench: batches of 16 mutants from the best 4 cases.
- [ ] The planted threshold bug is found within 512 evaluations at all 32 seeds; uniform cases find it at none.
- [ ] First users: the reverb decay (the shortfall in decibels), the limiter and
      `whatever_the_routes_the_output_stays_finite_and_bounded` (the peak), the filter (the peak after the input ends).
- [ ] `cargo xtask soak` scales the search with `MT_PROP_CASES`, and prints which phase found a failure.
- [ ] docs/testing.md says when a score helps and when it cannot (finding 5).

## G.5 Labels

- [ ] The report of G.4 can carry labels ("a voice was stolen", "a mode changed while a note was held"). The harness counts
      them per property and prints the shares when `MT_PROP_STATS` is set.
- [ ] A property may require a label in a minimum share of its cases, and fails with the measured share if the generator
      does not reach it.
- [ ] The three stuck-note properties and the voice-pool model get labels, and the shares are recorded here: they say what
      G.6 has to make more frequent.

## G.6 A simulator of the synth's control surface

Today's scenario schedules every note before the first sample, renders in blocks of 128 and edits only patches. The page
does more: it schedules inside a moving window, stops, seeks, loops, and changes the reverb, the effects and the kernel.

- [ ] One command type over the public surface of `Synth`: `schedule` and `schedule_pair` at any time (also late, and into a
      full queue), `clear`, `set_patch`, `set_reverb`, `set_effects`, `set_kernel`, `finish_builds` (or not, so that tables
      are still building while notes play), and `render` of a drawn length.
- [ ] Invariants after **every** render, not only at the end: the output is finite and within the limiter's ceiling, no more
      voices sound than exist, and every held voice belongs to a note the reference model still counts as sounding. At the
      end: silence and no held voice, as today.
- [ ] Swarm testing: each case first draws which kinds of command, which presets and which settings it may use, so that
      some cases are dense in one interaction.
- [ ] `check_all!` over every sequence of up to four commands from a small alphabet (one patch, two keys, mono and poly). The
      first cause of the stuck note needed three commands.
- [ ] If the owner makes it a law (open question 1): the same commands rendered in other block lengths give the same samples.
- [ ] The first cause of P.1, put back in a scratch build, is found by each of the three; the cases needed are recorded.

The page's own path (`player.ts` and `schedule.ts` over the real WASM) stays with synth-polish P.1 and the random walks of
`web/e2e/explore.spec.ts`.

## G.7 libFuzzer over choice sequences

- [ ] `Source::from_bytes`: a draw reads the fewest bytes that cover its bound, so a small change of bytes is a small change
      of the case. The trace still records the values.
- [ ] The simulator's generator and check move behind `mt-synth`'s `testing` feature, and `fuzz/` gets a `synth_scenario`
      target (`fuzz/` then depends on `mt-proptest` and `mt-synth`, both ours).
- [ ] A second target, `score_round_trip`: a valid score from `mt-core`'s own generators, written as `**kern`, MusicXML and
      MIDI and read back. Byte fuzzing rarely gets past the first parse error; this starts beyond it.
- [ ] A crash prints its choice sequence as a regression line. The fix starts by adding that line to the property's file in
      `tests/regressions/` and seeing `cargo test` fail on it.
- [ ] Measured against soak on the bench's order bug, built as a target: executions per second and time to the failure.
      `fuzz/README.md` gains the targets and `-use_value_profile=1`.

## Out of scope

- `web/src/testing/seeded.ts` keeps its simple generator. Edge bias or a score is ported there only when a bug in `web/`
  calls for it.
- Miri: the only `unsafe` is the FFI of `mt-synth-wasm` and one test allocator, which the WASM tests already run.
- A scheduled soak in CI stays dropped, as decided in archive/test-speed.md.

## Read from the code, not yet measured

The findings above come from reading the harness and the tests on 2026-12-06. Nothing was run. Before a step relies on one:

- **Finding 1** (no element is ever deleted) follows from the chunk sizes and the layout of the draws (1 for the voices, 1
  for the note count, 6 per note, 1 for the edit count, 4 per edit: 137 for case 2716). G.0 confirms it by shrinking the
  planted order bug with today's shrinker.
- **The 3.6 % for P.7** assumes the one failing corner is the only failing case of the 7,007. G.3 will say.
- **No cases-to-failure number exists yet** for any technique; every "finds it sooner" in this plan is a prediction that G.0
  turns into a column of the bench.
- **Whether `-use_value_profile=1` helps** on choice sequences is not known; G.7 measures it.
- **The shrinker accepts any failure**, not only the one it started from, so a shrunk case can show a different bug. Not
  changed by this plan; a step that meets it records it here.

Checked in the code: `mt-synth` has no `testing` feature yet (only `mt-core` has one), so G.7 adds it; `Synth::set_kernel` and
`Synth::finish_builds` are public, so both are commands of G.6; `Tpc::arbitrary` draws a 35-value range seven times in eight
and ±100,000 otherwise, about 200,000 cases in all, which is under the cap of G.3.

## Open questions for the owner

1. **Is block-length independence a law of the synth?** docs/synth.md says rendering is deterministic for an event list, a
   rate and a seed. If the samples must also not depend on how the frames are split into render calls, that is a strong
   check for G.6; if settings are smoothed per block, it is not a law, and the document should say so.
2. **Edge-biased draws change the cases of every property at once.** New failures are likely. Fix them all before G.2 lands,
   or land it with the failures recorded as soak's were?
3. **A property with a score costs twice the evaluations.** Acceptable inside the ten seconds, or search only under soak?
4. **`cargo-mutants`, once**, to measure how many planted code changes the properties notice? It is a new tool.
5. **Should a regression line fail when its case no longer prints the same** (G.1)? It catches a changed generator, and it
   also fires on a changed `Debug` form, where the line must be found again by hand.
6. **Kani** (bounded model checking) for proofs such as "`Rational` arithmetic cannot overflow unnoticed": wanted at some
   point? It is a new tool, and G.3 is tried first either way.
7. **Our own coverage feedback**, if G.7 shows that coverage finds what nothing else does: it would put a few `unsafe`
   callbacks for the compiler's instrumentation in `mt-proptest`, the third exception to `unsafe_code = "deny"`. Acceptable
   in principle, or does coverage stay in `fuzz/`?
8. **The order.** G.1 is first because synth-polish P.1 waits for it, and G.2 needs P.7 fixed. Should G.1 to G.3 run before
   Phase 1 step 1.11, or wait until the synth-polish fixes are in?

## Acceptance

- [ ] The bench table shows, per class of planted bug, the cases to failure before and after, and the shrunk sizes.
- [ ] One soak round with every step in place finds what round 1 found, in fewer evaluations; the count is recorded.
- [ ] `cargo test --workspace --all-features` stays within 12 s on the reference machine.
- [ ] docs/testing.md describes edge bias, `check_all!`, scores, labels and the fuzz targets, and when to use which.
