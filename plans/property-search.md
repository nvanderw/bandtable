# Property search

> **Parent:** [plans/README.md](README.md) (side track) · **Index:** [plans/README.md](README.md)
> **Status:** In progress (step G.5; G.0, G.9, G.1, G.8, G.2, G.3 and G.4 are done) · **Last updated:** 2026-12-08

`mt-proptest` finds failures by drawing uniform random cases: 256 per property in every run, and 4096 more per round of
`cargo xtask soak`. This plan replaces "more random cases" with searches that look where bugs are: at the edges of ranges,
over the whole of a small domain, uphill on a number the property measures, and along code paths a fuzzer has not yet
seen. It also repairs the shrinker, which today cannot reduce the failures the search already finds.

## What existed before G.0

G.1 has since replaced the shrinker's restart after every success, and G.8 the custom of keeping a failing line out of the
regression files.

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

| Failure ([synth-polish.md](archive/synth-polish.md)) | Size of the input space | Why random cases miss it | What finds it |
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
| Our own coverage feedback inside the test binaries | No (decision 7) | Needs compiler instrumentation and `unsafe` callbacks in `mt-proptest`. Coverage stays in `fuzz/`; if G.7 shows that coverage matters, the labels of G.5 become a coarse map for the search of G.4 |
| Concolic or symbolic execution (KLEE-style) | No | No maintained tool for Rust; solvers handle floating-point DSP badly; libFuzzer's comparison feedback (`-use_value_profile=1`) gives parsers most of the benefit |
| Bounded model checking (Kani) | **G.12** | A real proof tool for `Rational` overflow and the like, which no enumeration reaches; after G.3 has shown which laws are left |
| Mutation testing (`cargo-mutants`) | **G.11** | Does not search inputs: it breaks the code and checks that a property notices. It measures how strong the properties are |
| Deterministic simulation of a concurrent system (FoundationDB, TigerBeetle) | No | The core has no threads or clocks to simulate: the synth is a pure function of its calls, and `mt_server::routes::handle` is socket-free. The orders that matter are orders of calls, which G.6 generates |

## Laws every step keeps

- **Determinism.** A property fails on every machine or on none, whatever the thread count. Any search is seeded from the
  property's name, and its batch sizes are constants, never the number of threads.
- **Regression lines keep their meaning.** No step changes what a sequence of draws generates (finding 3).
- **The tests get no slower** (decision 3). The ceiling is the median of five runs of the whole Rust test run under
  `cargo-nextest`, measured in G.0 and fixed in G.9 at 6.76 s, so that the time nextest saves is not spent on searching. Synth
  work on `main` had raised the run to 10.88 s before G.2, so the ceiling is now that time (the owner's choice, 2026-12-06);
  G.2 went over it by 1.3 s and G.3 by 1.0 s more, which G.4 won back: 4.07 s against the ceiling's 9.42 s in one sitting. A
  step that adds evaluations (the search of G.4) pays for them with random cases saved in other properties, each named in the
  table of G.4 with its count before and after and what covers it instead (`check_all!`, edge bias or a score). Each step
  measures the run before and after, as archive/test-speed.md did. Deeper searching belongs to `cargo xtask soak`.
- **No new dependency and no `unsafe`** ([docs/dependencies.md](../docs/dependencies.md)). `mt-proptest` stays a leaf with at
  most nine files of under 350 lines; it has six beside `lib.rs` after G.8, and the steps add about two more. The three new
  tools (`cargo-nextest`, `cargo-mutants`, Kani) check our code and are linked into nothing.
- **A failure found on the way does not stop the plan** (decision 2). It goes on the list of known failures (G.8) with the
  plan step that will fix it, and the step that found it lands.

## The order

G.0, G.9, G.1, G.8, G.2, G.3, G.4, G.5, G.10, G.6, G.7, G.11, G.12. The numbers of G.0 to G.7 are kept because other plans
cite them. The plan runs next to Phase 1 and sets no order against its steps.

## G.0 A bench of planted bugs

Without a measurement, "searches better" is an opinion. The three real failures will be fixed by synth-polish, so the bench
is built from bugs planted in the harness's own tests, one per class.

- [x] Four planted properties in `mt-proptest`'s tests: a **corner** (fails at one corner of a 7 × 1001 grid), an **edge**
      (fails at the top of one range and an inner value of the other, which is the shape of P.7; added after a review, with
      the owner, because the corner alone would flatter G.2), a **threshold** (a smooth score over six byte draws that
      fails in a region of about one case in 10⁵), and an **order** (a list of up to 30 commands that fails only when
      three given commands occur in order, with other elements between).
- [x] For each, over 32 seed offsets: the cases to the first failure (or "none in 4096") and the length of the shrunk
      sequence. The table goes in this plan as the baseline, and each later step adds its column. The measurement is an
      `#[ignore]`d test, outside the timed run; the tests that always run hold each planted bug to its description.
- [x] The same two numbers for the three real failures while they are still open, replayed with
      `MT_PROP_SEED=0 MT_PROP_CASES=4096` on a commit before the fix of P.1, which is already on the synth-polish branch.
- [x] The time of the whole Rust test run on the reference machine, five runs, recorded here under `cargo test` and under
      `cargo-nextest`.

### The baseline (2026-12-06, WSL2, today's harness)

The bench is `crates/mt-proptest/tests/planted_bugs.rs`; the table is printed by
`cargo test -p mt-proptest --test planted_bugs -- --ignored --nocapture`. Each seed offset is a run of 4096 cases that no
other offset shares, and cases are counted from one. "Shrunk to the least" counts the seeds at which the shrinker reached
the failing sequence that is least in its own order (shorter first, then smaller draws); the corner, the edge and the
threshold always draw the same number of values, so only their values can shrink.

- The corner is the draws `6 1000` and the edge `1 1000`, each one case of 7,007.
- The threshold bug is a ball of 2,496,333,325 points among 256⁶, one case in 112,755, away from every edge. It is about a
  hundred times rarer than P.6 and has a single smooth slope, so it shows what a climbing search does on its own; P.6
  itself, which has two draws at an edge, is the realistic check and a first user of G.4. Synth-polish P.6 fixed the
  reverb on 2026-12-07, so the real failure is gone; G.4 chooses what stands in for it (a planted copy of the old filter,
  with gain `low` at DC, or a replay of the commit before the fix) when it is planned.
- A command of the order bug is three draws, and its three commands are each one of 96. The least failing sequence has 10
  draws: the length and the three commands.

| Planted bug | Seeds of 32 that find it in 256 cases | In 4096 | Median cases to the failure | Shrunk to the least | Median draws | Most |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| Corner | 0 | 19 | 1539 | 19 of 19 | 2 | 2 |
| Edge | 1 | 15 | 2254 | 15 of 15 | 2 | 2 |
| Threshold | 0 | 0 | none | – | – | – |
| Order | 8 | 29 | 786 | 1 of 29 | 55 | 91 |

The three real failures, on commit 8a7f693 (before the fix of P.1):

| Real failure ([synth-polish.md](archive/synth-polish.md)) | First failing case of 4096, counted from zero | Draws of the case | Draws after shrinking |
| :--- | ---: | ---: | ---: |
| P.7 `unison_gains` | 3200 | 2 | 2: `1 1000`, two copies at a spread of 1.0 |
| P.6 `reverb_any_settings_decay` | 1118 | 6 | 6: `0 85 159 0 102 222` |
| P.1 `no_stuck_notes_with_edits` | 2716 | 137 | 137: still 19 notes and 5 edits; the test took 47 s |

The whole Rust test run, tests already built, five runs each: `cargo test --workspace --all-features` took 9.80, 9.79,
9.81, 10.02 and 10.07 s (median 9.81 s); `cargo nextest run --workspace --all-features` took 6.53, 6.63, 6.76, 6.96 and
7.32 s (median 6.76 s). All tests passed under both.

## G.1 A shrinker that knows where the elements are

First, because synth-polish P.1 has a failure nobody can read.

- [x] `Source` records, beside the trace, the span of draws of each element that `vec_of` generates and the index of the
      list's length draw. The draws themselves do not change.
- [x] A shrink pass deletes one element: its span is removed and its list's length draw is lowered by one, in one candidate.
      It runs before the chunk deletions. It goes from the last element to the first, and not "on the longest lists
      first" as planned: one pass tries every element of every list anyway, and going backward keeps the spans before
      the deleted one in place.
- [x] A pass carries on from where it succeeded and does not start again at the first candidate (finding 2).
- [x] The planted order bug shrinks to exactly its three commands at every seed that finds it (29 of 32 today); the bench
      records the replays spent.
- [x] Case 2716 of `no_stuck_notes_with_edits` (if still open) is shrunk again, and its size before and after is recorded
      here and in synth-polish P.1.
- [x] A regression line records the `Debug` form of its case as a comment (finding 3). The lines of the six files of today
      had no such comment: each got one, written by a replay, in this step.
- [x] A changed generator is seen (decision 5, and the owner's choice among three ways on 2026-12-06): a replay whose
      case no longer prints as its comment says rewrites the comment, so the file shows as changed in `git status`. It
      does not fail, because a renamed field changes the `Debug` form too, and nothing is printed, because nextest and
      `cargo test` both hide what a passing test prints. This serves this warning only: the report of G.8 and the shares
      of G.5 get their own answer in their steps. A read-only checkout (CI) shows nothing; the change is seen by whoever
      next runs the tests in a working tree. A check that fails when the tests leave such a file changed was offered
      after a review, and the owner left it out.

A follow-up to this step (the owner's choice, after the same review), done in a commit of its own: 24 lists in the
generators of `mt-io`, `mt-core`, `mt-corpus`, `mt-server` and `mt-synth` drew a length by hand and looped, so the shrinker
could not see their elements. They now use `vec_of`, which makes the same draws: no regression line changed its case. Among
them are the parts, staves, voices and chords of `arbitrary_score` and `arbitrary_notation_score`, which most round-trip
properties are built on; a part is named after it is drawn, so that it can be deleted whole. Left as they are:

- lists whose length is tied to another draw (the columns of a TSV table) or is fixed;
- `TempoMap::arbitrary`, whose segments carry a running start (the owner's choice: at most five segments of two draws);
- the measures of `arbitrary_layout`, whose elements make no draws, so lowering the length already removes them;
- the mutation loops of the `mt-io` fixture tests, where each step's bounds depend on what the earlier steps left.

A second follow-up, also the owner's choice and also a commit of its own: `Source::picks` gives up to N picks from a
slice, which thirteen of these generators spelled out by hand. It makes the same draws as they did.

### After G.1 (2026-12-06, WSL2)

The bench now runs its cases on one thread, so that the shrinker's replays can be counted; the cases found are the same.

| Planted order bug | Shrunk to the least | Median draws | Most | Median replays |
| :--- | ---: | ---: | ---: | ---: |
| Before (the harness of G.0) | 1 of 29 | 55 | 91 | 4096, the whole budget |
| After | 29 of 29 | 10 | 10 | 101 |

The corner and the edge are unchanged: 2 draws, 18 and 16 replays at the median, before and after.

| Case 2716 of `no_stuck_notes_with_edits` | Draws | The case | Time of the test |
| :--- | ---: | :--- | ---: |
| Before | 137 | 3 voices, 19 notes, 5 edits | 47 s |
| After | 19 | 1 voice, 2 notes, 1 edit | 11 s |

After: `Scenario { voices: 1, notes: [(1199, 1, 200, 3, 1), (1199, 0, 200, 0, 1)], edits: [(0, 3, 107, 25)] }`, choices
`0 1 0 1 1199 0 3 0 0 0 1199 0 0 0 0 0 3 107 25`. The shrinker accepts any failure, so this could have been another
cause than the one case 2716 first showed. Either way the fix of synth-polish P.1's second cause covers it: both cases
failed before that fix and both pass with it, as lines of its regression file.

## G.2 Edge-biased draws

- [x] In random mode `Source::below` returns 0 or `bound − 1` in one draw of eight, and `i64_in` (so `i32_in` too) gives
      one of its ends, -1, 0 or 1 in one draw of eight; a value of these outside the range is moved to its nearer end. The
      trace records only the value, so replay and shrinking are unchanged.
- [x] The planted corner bug is found within 256 cases at all 32 seeds. The edge bug is found at 23: the target is changed
      for it (the owner's choice, 2026-12-06), because a higher share costs the order bug more than it gains, and G.3
      checks a domain of the edge's size whole.
- [x] Every property now sees other cases. The full run passes; one soak round found one new failure, which is on the list
      of known failures (G.8), owned by synth-polish P.8.
- [x] Run time measured: 10.88 s on `main` and 12.22 s with G.2. The ceiling moves to `main`'s time, and G.4 wins back
      G.2's 1.3 s (the owner's choice, 2026-12-06).

### After G.2 (2026-12-06, WSL2)

The bench, at one edge draw in eight and, for comparison, one in four:

| Planted bug | Seeds of 32 that find it in 256 cases | In 4096 | Median cases to the failure | Shrunk to the least |
| :--- | ---: | ---: | ---: | ---: |
| Corner, before (G.1) | 0 | 19 | 1539 | 19 of 19 |
| Corner, 1 in 8 | 32 | 32 | 48 | 32 of 32 |
| Corner, 1 in 4 | 32 | 32 | 23 | 32 of 32 |
| Edge, before (G.1) | 1 | 15 | 2254 | 15 of 15 |
| Edge, 1 in 8 | 23 | 32 | 97 | 32 of 32 |
| Edge, 1 in 4 | 29 | 32 | 41 | 32 of 32 |
| Order, before (G.1) | 8 | 29 | 786 | 29 of 29 |
| Order, 1 in 8 | 5 | 27 | 1076 | 27 of 27 |
| Order, 1 in 4 | 1 | 15 | 1215 | 15 of 15 |

The threshold bug is found by none, as before. The order bug loses: its commands are inner values, and an edge draw
spends a draw of the list on a value that is never one of them. At one in four that loss halves the seeds that find it
in 4096 cases, for six more seeds of the edge bug, so the share stays at one in eight.

The soak round (`MT_PROP_SEED=0 MT_PROP_CASES=4096`) failed in one property, `envelope_exponential_levels_and_idle`, at case
1683: an exponential release restarted a hair above the −80 dB floor gets a ratio of exactly 1 and never ends
([synth-polish.md](archive/synth-polish.md), P.8). Its line is a known failure; `KNOWN_FAILURES` is 3. Every other property
passed its 4096 cases, including P.6 and P.7, whose random cases are reported and not failed while they have known failures.

The whole Rust test run, tests built, five runs each, wall time from Windows through WSL: `main` took 10.75, 10.97, 10.89,
10.63 and 10.88 s (median 10.88 s); with G.2, 12.37, 12.22, 12.06, 11.81 and 12.51 s (median 12.22 s). `main` was already
above the 6.76 s of G.9 before G.2: the synth's tests of the loudness rule and the presets came since. Most of G.2's cost
is where it was expected: `the_same_holds_when_settings_are_edited_while_notes_sound` went from 3.3 to 5.8 s (a full list
of 120 edits now comes in one case of 16), and the alias tests of the sync, formant and pulse tables from 1.1 to 1.6 s
more each (they draw their top pitches more often).

## G.3 All the cases of a small domain

- [x] An enumerating mode of `Source`: a depth-first walk of the tree of draws, in which each leaf is one case and the next
      leaf raises the last draw that is below its bound. It visits every case once, in lexicographic order of the draws
      (`crates/mt-proptest/src/exhaustive.rs`), which is the shrinker's order when every case has as many draws, as in
      all 31 properties below. The first failing case is then the least and is not shrunk.
- [x] `check_all!(name, generator, property)` runs every case. It fails if the domain has more cases than a cap (2²⁰) or
      contains an unbounded draw (`any_u64`): a check that says "all" must not sample. It counts the domain with the
      generator alone before any property runs, then evaluates the cases in batches on the harness's threads. It replays
      regression lines and known failures first, as `check!` does, so `unison_gains` converts while P.7 is open. Its
      known failures are exact: the walk skips the listed cases and fails on any other.
- [x] The call sites are audited, by counting every property's domain in one run of the tests (a temporary instrument,
      not committed). Of the 127 properties it counted, 34 have a domain under the cap, 5 draw `any_u64`, and 88 are over
      the cap. Six more were so far over that counting them ran past the test timeout: the three Roman-numeral laws, the
      filter's modulated-cutoff property and the two fixture-mutation properties of `mt-io`.
      31 of the 34 become `check_all!`; the list is below.
- [x] The run time of the converted properties is measured, and with it the rule: a property converts when its domain is
      under the cap **and** the whole walk takes about a second or less in a debug build. The cap stays at 2²⁰ cases.

### After G.3 (2026-12-06, WSL2)

The 31 properties that now check every case, by crate, with the number of cases:

| Crate | Property and cases |
| :--- | :--- |
| `mt-core` | `interval_simple_plus_inversion` 120, `interval_display_from_str` 301, `meter_levels_nest` 96, `meter_downbeat_weight` 96, `spelled_display_from_str` 385, `tuning_spelled_octave_is_two_to_one` 385, `tuning_table_ignores_spelling` 385, `spelled_tpc_shifts_by_fifths` 115,885, `spelled_midi_shifts_by_semitones` 115,885, `spelled_difference_of_sum` 115,885, `spelled_equal_midi_means_zero_semitone_difference` 148,225, `tpc_letter_alteration_round_trip` 200,246, `tpc_pitch_class_is_spelling_semitones` 200,246, `duration_tuplet_sums_exactly` 249,600 |
| `mt-corpus` | `alias_constructor_invariants` 4, `file_entry_constructor_invariants` 24, `source_constructor_invariants` 1,152, `piece_entry_constructor_and_status_invariants` 192 |
| `mt-playback` | `playback_small_scores_have_a_patch_per_voice` 16, `playback_default_pan_in_range_and_ordered` 820 |
| `mt-synth` | `unison_positions` 6, `synth_pan_constant_power` 2,001, `kernel_weights_bounded_monotone` 3,072, `synth_new_matches_validate` 6,480, `unison_gains` 7,007, `levels_continuous_in_pitch` 9,001, `effect_settings_set_get_and_range` 9,027, `oscillator_pulse_no_dc_and_bounded` 14,416, `lfo_range` 20,000, `oscillator_pulse_half_is_square` 28,000, `patch_params_set_get_and_range` 112,336 |

Under the cap but left sampled, because the whole walk costs too much: `delay_impulse_decays` (34,236 cases, 44.6 s: each
renders an impulse through the delay), `outbound_order_and_idempotence` (597,871 cases, 9.7 s) and
`synth_output_nyquist_invariant` (159,984 cases, 1.7 s).

Eight of the 31 have fewer cases than the 256 they drew before, so they are proved and cheaper at once. The largest
walk was `spelled_equal_midi_means_zero_semitone_difference`, about 1.1 s at 290,521 cases, before the review below cut it
to 148,225. The whole Rust test run, measured as in G.2
after a restart of WSL: `main` (G.2) 11.75 to 12.06 s (median 11.84 s), G.3 12.34 to 12.88 s (median 12.86 s), so G.3
adds 1.0 s; the owner's choice (2026-12-06) is that G.4 wins it back with G.2's.

Every converted property passes all of its cases, except `unison_gains`, whose known failure (P.7) keeps its failing cases
from failing the run. Counting its domain answers the question in "Read from the code": **six** of its 7,007 cases fail,
not one: every count of copies from 2 to 7 at a spread of 1.0. With uniform draws that was one case in 1,168 (a 20 % chance
in 256 cases), and with G.2's edges about one in 19. All six are now listed as known failures, and `KNOWN_FAILURES` is 8.

**The proof is over the generator's domain, not the type's.** The mt-core, mt-corpus and mt-playback properties walk the
values their generators make: `Tpc` at positions −100,000 to 100,000, spelled pitches in octaves −1 to 9 with up to a
double accidental, 96 time signatures. Most of the mt-synth ones draw a float on a grid (a spread or pan in thousandths, a
rate in hundredths of a hertz, pitch in whole cents), so a law between two grid points is not proved.

**What the full review of G.3 found and changed (2026-12-07):**

- With a known failure, the walk stopped at the first failing case and passed. For `unison_gains` that was case 2,001 (the
  known line itself), so its 5,005 later cases never ran. Now the walk skips only the listed cases and fails on any other.
- `SpelledPitch::arbitrary` drew a natural on two thirds of its draws as well as among its accidentals, so a walk met each
  natural three times: 539 cases for 385 pitches, and 290,521 pairs for 148,225. It now draws the alteration directly.
- The corpus constructor properties now vary every field their constructor rejects when empty.
- `Source` records the bound of every draw in every mode, which replaces the walk's own mode; `check!` and `check_all!`
  share one search for the lowest failing case and one way to record a failure.
- **A bug left open (the owner's choice, for a later pass of fixes):** `Tpc::from_letter(letter, alteration)` multiplies
  the alteration by 7 in `i32` before adding the letter's place, so at `Tpc::new(i32::MIN)` (letter B, alteration
  −306,783,379) it returns `None` though the position fits. The walk does not reach it, as `Tpc::arbitrary` stops at
  ±100,000. No wrong pitch gets in today: the DCML importer rejects such a position on its MIDI check.
- The outbound-license laws stay sampled (the owner's choice): a walk over the 512 subsets of `License::ALL` would prove
  them, since `LicenseSet` is a set, and was considered.

The same mode will later give the brute-force oracle that [docs/probabilistic-models.md](../docs/probabilistic-models.md)
asks for on toy models. Nothing is built for that here.

## G.4 Climbing a score

- [x] A property may return a report that carries a score to maximize beside its verdict. Properties that return `bool`,
      `()` or a `Result` run exactly as today.
- [x] After its 256 random cases, a property with scores gets 256 evaluations of search, in every run and not only under
      soak (decision 3): fixed batches of mutants of
      the best few cases, evaluated in parallel, the winner chosen by score and then by lowest number. The mutations: move a
      draw by one, set it to an edge, redraw it, redraw everything after it, and duplicate or delete an element (the spans
      of G.1). `Source` records the bound of each draw so that a mutant stays in range. Starting values, to be tuned on
      the bench: batches of 16 mutants from the best 4 cases. **Tuned to batches of 4 mutants of the one best case, and a
      move of 1, 2, 4 … steps, drawn twice as often as each other mutation** (below).
- [x] The planted threshold bug is found within 512 evaluations at all 32 seeds; uniform cases find it at none.
- [x] First users: the reverb decay (the shortfall in decibels), the limiter and
      `whatever_the_routes_the_output_stays_finite_and_bounded` (the peak), the filter (the peak after the input ends).
      **The filter's peak is taken over the whole run**: its input never ends before the case does.
- [x] The evaluations the search adds are paid for (the law "the tests get no slower"). A property may set its own number
      of random cases, and `MT_PROP_CASES` scales it for soak in the same proportion. The table goes here: each property
      that runs fewer random cases, its count before and after, what covers it instead, and the bench or the argument that
      shows nothing is lost. The whole run is at or under the ceiling (the run before G.2, see the law above), so the
      1.3 s G.2 added, the 1.0 s of G.3 and the 1.0 s of synth-polish P.5's pads (their alias tests and table builds)
      are won back too. The two are measured in one sitting: the same commit of `main`
      measured 10.88 s before a restart of WSL and 11.84 s after it. **No property runs fewer cases** (the owner's choice,
      2026-12-08: make the tests cheaper, found by profiling, and push well past the ceiling so that later coverage has
      room); the table is therefore empty, and what paid is below.
- [x] `cargo xtask soak` scales the search with `MT_PROP_CASES`, and prints which phase found a failure.
- [x] docs/testing.md says when a score helps and when it cannot (finding 5), and its "Test speed" section no longer says
      that every property runs 256 cases: it gives the rule for a property's own count.

### After G.4 (2026-12-08, WSL2)

**The search** (`crates/mt-proptest/src/search.rs`). A passing case with a score is offered to `Best`, which keeps the best
(by score, then by the lower number). Mutant `n` is drawn with the seed of case `n`, from the best as it stood before its
batch, so the run is the same on any number of threads. A failure is shrunk and recorded as any other, with the origin
`search evaluation N`. `Source::continued` replays a mutant's recorded draws and then draws at random, so a mutation that
lengthens a list still makes a full case.

Tuning on the bench, in an ordinary run (256 cases and 256 evaluations of search), seeds that find the planted threshold:

| Batch | Seeds of 32 | Seeds of 256 |
| :--- | ---: | ---: |
| 16 mutants of the best 4 (the plan's start) | 16 | – |
| 8 of the best 2 | 24 | – |
| 4 of the best 1 | 29 | – |
| 8 of 2, a list mutation not drawn where the case has no list | 32 | 233 |
| 4 of 1, the same | 32 | 247 |
| 8 of 2, a move twice as likely, in steps of 1, 2, 4 … | – | 250 |
| **4 of 1, the same (kept)** | **32** | **255** |

A smooth slope rewards following the best case closely: four mutants of one parent move twice as far in 256 evaluations as
eight of two. The always-run test holds 32 seeds of 32 under the name `planted_threshold`; the bench, under its own names:

| Planted bug | Seeds of 32 that find it in 256 cases | In 4096 | Median cases to the failure | Median draws shrunk |
| :--- | ---: | ---: | ---: | ---: |
| Threshold, no score | 0 | 0 | none | – |
| Threshold, scored | 0 | 32 | 4178 | 6 |

and in an ordinary run of 512 evaluations, 255 seeds of 256, a median of 350 evaluations. (Its random cases find nothing:
"4178" counts the 4096 random cases and 82 of search.)

**The old P.6.** Synth-polish P.6 fixed the reverb, so the stand-in is a scratch build with the fix reverted, the reverb
property scored by its shortfall in decibels: random cases alone find it at 30 seeds of 32, with the search at 32 of 32
(the two others found at search evaluations 262 and 271). Not committed.

**What paid for it.** The branch at the start of G.4 took 12.46 to 12.93 s; every saving was found with `perf` (frame
pointers, `--call-graph fp`) and keeps the tables bit for bit: a hash of every sample and gain of every kernel and family
(`509a8914639403d6`) is the same before and after each.

| Change | Measured |
| :--- | :--- |
| `libm` at `opt-level = 3` in the dev profile: its `pow` was 53 % of the stuck-note property with edits | that property 35.6 s → 19.3 s of CPU |
| A family build copies the frames the tables in use hold (the classic shapes, families built before) instead of building them again | run 7.45 s, the edits property 2.06 s |
| Leveling: a constant table in place of a `pow` per band, levels at unit gain taken once per search, no `log10` for a harmonic of no power | build of every table of every kernel and family, debug: 0.54 s → 0.51 s |
| FFT: the stages that only copy a bin across its run of zeros are skipped | build 0.37 s |
| The bisection decides its steps from the gains already measured, after a few secant steps: 6.3 loudness measurements in place of 24 | build 0.27 s |
| A frame's coefficients taken once for its 28 tables, not 56 times | build 0.22 s |
| The FFT's twiddles laid out stage by stage, read in order | build 0.19 s; run 4.75 s |
| `alias_spectrum.rs`: the window computed once, not for every spectrum | – |
| The arch check: the directory walk's file types, the directories with sources known from the walk, files read on 8 threads (9p under WSL) | 2.0 s → 0.34 s |
| `mt-core`, `mt-io`, `mt-corpus`, `mt-playback` at `opt-level = 3` | run 4.27 s → 3.90 s; a rebuild after an edit of `mt-core` 3.9 s → 4.0 s |

The whole Rust test run, five runs each, alternating, in one sitting: the ceiling (d611d57, the run before G.2) 8.74 to 9.75 s,
median **9.42 s**; G.4 3.72 to 4.12 s, median **4.07 s**, 57 % under it with 24 more tests. `wavetable/tables.rs` passed 350
lines with the frame copy, so `TableSet` and `Fade`, which touch no private field, moved to `wavetable/table_set.rs`.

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
- [ ] The same commands rendered in other block lengths give the same samples, bit for bit (the law of G.10, here over the
      whole control surface). A state that still leaks across a block boundary is fixed here or put on the list of G.8.
- [ ] The first cause of P.1, put back in a scratch build, is found by each of the three; the cases needed are recorded.

The page's own path (`player.ts` and `schedule.ts` over the real WASM) is left to the random walks of
`web/e2e/explore.spec.ts`: the owner dropped synth-polish P.1's check of it
([archive/synth-polish.md](archive/synth-polish.md)).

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

## G.8 A list of known failures that can only shrink

Decision 2. Today a failure that soak finds is written down in a plan and its line is kept out of the committed regression
file, so nothing checks that it still fails, and nothing notices when it is fixed. G.2 will also find failures within the 256
cases of a normal run, where leaving a line out is not enough.

- [x] `tests/known_failures/<property>.txt` beside `tests/regressions/`: choice sequences in the same form, each with a
      comment naming the plan step that will fix it.
- [x] A line of that file is replayed in every run and **must fail**. When it passes, the test fails and says to move the
      line to `tests/regressions/`, so a fix cannot land without the line becoming a regression test.
- [x] While a property has a known failure, its random cases still run, and a failure among them is reported in the test's
      output. It does not fail the run, it is not shrunk, and nothing is written to `tests/regressions/`: a shrink costs
      up to 4096 replays, and a recorded line would fail the next run. The harness cannot tell a second bug in that
      property from the first, and this is the price: it is recorded here per property, and it ends when the line is moved.
      The output of a passing test is hidden, so the report (the case's number and its draws) is read with
      `cargo nextest run -p <crate> --success-output final`.
- [x] `cargo xtask check` holds the ratchet, in its `arch` target, which CI already runs on every change under `crates/`:
      the number of lines over all `tests/known_failures/` files must equal `KNOWN_FAILURES` in
      `xtask/src/arch/known_failures.rs`, every line is draws the harness can read (it skips any other line without a
      word), and every line names a plan file that exists and a step. "Must equal" is stricter than the planned "may
      not exceed": a fix that removes a line has to lower the number in the same commit, or the number could later hide
      a new failure.
- [x] The three failures of soak round 1 move to this list while they are open, and docs/testing.md describes the list in
      place of "keep the regression line out of the committed file".

The known failures at the end of this step, all in `mt-synth` and all owned by [synth-polish.md](archive/synth-polish.md)
(`KNOWN_FAILURES` was 2; G.2 added P.8's line, and G.3 the other five failing cases of `unison_gains`, which since G.3 is
walked whole and fails on any case not listed, so `KNOWN_FAILURES` is 8):

| Property | Lines | Owner | Its random cases |
| :--- | ---: | :--- | :--- |
| `unison_gains` | 1 | P.7 | A second bug in the gains of unison copies would go unseen |
| `reverb_any_settings_decay` | 1 | P.6 | A second bug in the reverb's decay or its finiteness would go unseen |

With these in place the two properties pass a round of 4096 cases, each reporting its failing case (1118 and 3200), so
`cargo xtask soak` no longer stops at round 1 on them. An ordinary run replays two more cases (one burst through the
reverb, one unison case), and a failing random case of these properties now costs no shrink.

What this step does not guard, to be weighed when a generator of these properties changes (G.3 means to make
`unison_gains` a `check_all!`, which must then honor known failures or wait for P.7; G.6 reworks the stuck-note
scenario): a known line's draws mean what today's generator makes of them, as a regression line's do, and no `Debug` form
is kept beside them. The failure message tells the fixer to compare the counterexample with the line's description.

The stuck note's second cause (synth-polish P.1) was a third known failure while this step was built, with two lines: the
case as G.1 shrinks it, and case 2716 as it was. Its fix reached `main` first, so when the branch was rebased onto `main`
both lines went to `tests/regressions/no_stuck_notes_with_edits.txt` and `KNOWN_FAILURES` went from 4 to 2.

## G.9 `cargo-nextest`

Asked for by the owner on 2026-12-06. Measured that day under WSL2 on this branch, tests already built, 1028 tests in 36
binaries: `cargo test --workspace --all-features` took 9.6 to 9.8 s (three runs), and
`cargo nextest run --workspace --all-features` took 6.3 to 6.5 s (four runs; 4.5 to 4.7 s of it running tests).

- [x] The `test` step of `cargo xtask check` and the rounds of `cargo xtask soak` run `cargo nextest run`, with the install
      command as the step's requirement, as `cargo-deny` has. Soak takes the step's command and its requirement from
      `check`, so there is one copy of each, and a machine without the tool is told how to install it. No soak round was
      run in this step. It was checked only that `cargo nextest run` accepts soak's arguments (`--no-fail-fast` with the
      rest), on one test and without the two variables; the first soak round of a later step is the full check.
- [x] CI installs the tool (`xtask/src/ci/spec.rs`), as it installs `cargo-deny`. There is no `.config/nextest.toml`: the
      project sets nothing. The plan had `success-output = "final"` there, so that a warning from a passing property would
      be seen; tried, it prints the test harness's own lines for every one of the thousand passing tests. What a passing
      property has to say reaches the reader another way, which G.1 settles. `xtask/src/ci/spec.rs` is now at its cap of
      350 lines: the next change to it first moves the table of jobs to a file of its own beside it.
- [x] The ceiling of the law "the tests get no slower": **6.76 s**, the median of 6.53, 6.63, 6.76, 6.96 and 7.32 s (G.0's
      runs, the same command; the switch changes no test). Runs taken later that day on a busy machine ranged from 7.1 to
      12.1 s, so a step compares its before and after back to back, and against this number only on a quiet machine.
- [x] nextest runs each test in a process of its own and runs no doc-tests. Checked: no test relies on state shared with
      another test (fixtures are built once per test already; the only statics shared within a test binary are three
      counters that number temporary directories, and every such directory also carries the process's number), and the
      harness's own test of writing and replaying a regression file passes under it.
      docs/testing.md says that a crate with its first doc example also needs `cargo test --doc`.
- [x] docs/build-and-check.md and the README name the tool and its install command, docs/dependencies.md records the
      approval, and docs/testing.md gives the measured times.

## G.10 The samples do not depend on the block length

Decision 1: a law of the synth. One test holds it today for notes alone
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

Decision 4. After G.3, so that the converted properties are what gets measured.

- [ ] Run on `mt-core` and `mt-theory` first (small, fast to test, and a missed mutant there is a musical bug), under WSL2.
      Then `mt-proptest` itself, and `mt-synth` only if the time allows: a rebuild and a test run per mutant.
- [ ] Run on the tool's own copy of the tree, never `--in-place`, and with nextest as the test tool: every caught mutant
      makes a property fail, and a failing property shrinks its case and writes a regression line, which must not land
      in the repository. In `mt-synth` a caught mutant can cost a full shrink.
- [ ] The table goes here: mutants per crate, caught, missed, timed out. Each missed mutant is sorted into "equivalent
      code", "a property is missing" (the property is written), or "a known gap" with its reason.
- [ ] The install command and how to run it go in docs/build-and-check.md. It is not a step of `cargo xtask check`.

## G.12 Kani

Decision 6. After G.3 has shown which laws enumeration leaves unproven.

- [ ] Kani installed under WSL2 (it brings its own pinned toolchain; Linux and macOS only), with the install command in
      docs/build-and-check.md. First of all, `cargo kani` compiles `mt-core`, which is Rust 2024 on our own pinned
      toolchain. If it does not, that is recorded here and the step stops.
- [ ] First proofs, in `mt-core`, the small ones first: the reductions of `Tpc` and intervals stay in range. Then
      `Rational` arithmetic either gives the exact result or reports overflow, for all inputs within the widest bound on
      which Kani finishes (64-bit multiplication and a loop for the greatest common divisor are hard for its solver); the
      bound and the time are recorded. The list of harnesses and what each proves goes here.
- [ ] Where the harnesses live and how they are kept out of a normal build is decided with the owner before the first one
      is committed (a `#[cfg(kani)]` module needs a line in `[workspace.lints]` for the unknown `cfg`).
- [ ] Not a step of `cargo xtask check` unless a proof runs in seconds; the times are recorded here.

## Out of scope

- `web/src/testing/seeded.ts` keeps its simple generator. Edge bias or a score is ported there only when a bug in `web/`
  calls for it.
- Miri: the only `unsafe` is the FFI of `mt-synth-wasm` and one test allocator, which the WASM tests already run.
- A scheduled soak in CI stays dropped, as decided in archive/test-speed.md.

## Read from the code, not yet measured

The findings above come from reading the harness and the tests on 2026-12-06. G.0 has since measured the first of them.
Before a step relies on one:

- **Finding 1, measured by G.0.** The planted order bug was shrunk to its three commands at 1 seed of the 29 that found it,
  and to a median of 55 draws where 10 is the fewest; case 2716 kept all of its 137 draws. So "cannot delete an element" is
  true of nearly every case and not of every one: a list can still lose its last elements through its length draw.
- **The 3.6 % for P.7, measured by G.3.** It assumed the one failing corner was the only failing case of the 7,007. The
  walk of every case found six (every count of copies from 2 to 7 at a spread of 1.0), so the chance was about 20 %.
- **The target of G.2, measured by G.2.** The reading was that, with an edge in one draw of eight, 256 cases would miss
  the planted corner (about one case in 84) at about one seed in 20, and the planted edge (about one in 126) at one seed
  in 8. The bench found the corner at all 32 seeds and the edge at 23, and the edge's target was changed.
- **No cases-to-failure number exists yet** for any technique but today's; every "finds it sooner" in this plan is a
  prediction that becomes a column of the bench.
- **Whether `-use_value_profile=1` helps** on choice sequences is not known; G.7 measures it.
- **The shrinker accepts any failure**, not only the one it started from, so a shrunk case can show a different bug. Not
  changed by this plan; a step that meets it records it here.

Checked in the code: `mt-synth` has no `testing` feature yet (only `mt-core` has one), so G.7 adds it; `Synth::set_kernel` and
`Synth::finish_builds` are public, so both are commands of G.6; `Tpc::arbitrary` draws a 35-value range seven times in eight
and ±100,000 otherwise, about 200,000 cases in all, which is under the cap of G.3.

## The owner's decisions (2026-12-06)

1. **Block-length independence is a law of the synth.** The samples do not depend on how the frames are split into render
   calls. The synth does not hold it yet; G.10 makes it so.
2. **A step lands with its failures recorded.** Failures found while this plan runs go on a list that can only shrink (G.8)
   and are fixed in another pass.
3. **A property with a score gets its search in every run**, twice the evaluations (256 random cases and 256 of search),
   and the tests as a whole get no slower: the time comes from random sampling that a better search makes unnecessary in
   other properties, named one by one. The ceiling is the time under nextest, so that nextest's saving is not spent.
4. **`cargo-mutants`: yes** (G.11).
5. **A regression line records the `Debug` form of its case, and a replay that prints differently warns.** It does not
   fail.
6. **Kani: yes** (G.12).
7. **No coverage feedback of our own.** Coverage stays in `fuzz/`; no `unsafe` in `mt-proptest`. If G.7 shows that coverage
   matters, the labels of G.5 serve the search of G.4 as a coarse map.
8. (Withdrawn on 2026-12-08: an order of this plan before Phase 1 step 1.11 was recorded here, but the owner never set one.)

Also on that day the owner asked for `cargo-nextest` in place of `cargo test` (G.9), and after a review of this plan chose:
control-rate updates tied to a count of frames for G.10; random cases that run but are neither shrunk nor recorded while a
property has a known failure, and a committed count together with a plan step on every line, for G.8.

## Acceptance

- [ ] The bench table shows, per class of planted bug, the cases to failure before and after, and the shrunk sizes.
- [ ] One soak round with every step in place finds what round 1 found, in fewer evaluations; the count is recorded.
- [ ] The whole Rust test run, as the median of five runs on the reference machine, is at or under the ceiling (10.88 s
      since G.2; 6.76 s at G.9).
- [ ] The list of known failures is empty, or each of its lines names an open step of a plan.
- [ ] docs/testing.md describes edge bias, `check_all!`, scores, labels, the list of known failures and the fuzz targets,
      and when to use which.
