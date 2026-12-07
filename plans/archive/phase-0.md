# Phase 0 plan: workspace, IR, importers, synth port, piano roll

> **Parent:** [META-PLAN.md §8, Phase 0](../../META-PLAN.md#8-roadmap-each-phase-ends-on-a-measurable-exit-criterion) ·
> **Index:** [plans/README.md](../README.md) **Status:** Done (all 13 steps; the manual browser check of 0.12 was completed by
> the owner) · **Last updated:** 2026-11-27

**Exit criterion:** any Bach chorale loads, displays and plays.

## How to work through this plan

- Each step is one commit on `main`, made after `cargo xtask check` passes
  ([docs/build-and-check.md](../../docs/build-and-check.md)).
- That commit ticks the step's boxes and updates the status line above and [plans/README.md](../README.md)
  ([docs/git-workflow.md](../../docs/git-workflow.md)).
- If a step grows too big for its section, split it into a subplan under `plans/phase-0/`.

Type and module names are proposals. Change them freely, but keep the invariants, and update this plan when you do.

## Steps

The "Acceptance" list in each step's section must be fully ticked before that step's box is ticked here.

- [x] [0.1 Workspace skeleton, lint config and `xtask`](#01-workspace-skeleton)
- [x] [0.2 Pitch and interval](#02-pitch-and-interval)
- [x] [0.3 Time and meter](#03-time-and-meter)
- [x] [0.4 Score IR](#04-score-ir)
- [x] [0.5 Tempo map and piano roll](#05-tempo-map-and-piano-roll)
- [x] [0.6 `**kern` parser](#06-kern-parser)
- [x] [0.7 MIDI export and import](#07-midi)
- [x] [0.8 MusicXML import](#08-musicxml-import)
- [x] [0.9 Synth port and `mt-cli render`](#09-synth-port)
- [x] [0.10 WASM build](#010-wasm-build)
- [x] [0.11 Server](#011-server)
- [x] [0.12 Web shell](#012-web-shell)
- [x] [0.13 Exit check over all chorales](#013-exit-check)

```text
0.1 → 0.2 → 0.3 → 0.4 → 0.5 → 0.6 → 0.7 → 0.8 ─┐
  └──────────────→ 0.9 → 0.10 ──────────────────┼→ 0.11 → 0.12 → 0.13
```

The synth track (0.9–0.10) depends only on 0.1, so it can be done in parallel with the IR and importer track.

## Module layout (by feature)

Each directory is a feature module with a `mod.rs` ([docs/code-style.md](../../docs/code-style.md)). This is the target layout
at the end of Phase 0. Each step creates its part.

```text
Cargo.toml  rust-toolchain.toml  clippy.toml  rustfmt.toml  deny.toml  .cargo/config.toml
xtask/src/            check/  codegen/  wasm/
crates/
  mt-core/src/        pitch/  interval/  time/  meter/  key/  score/  performance/
  mt-io/src/          kern/  midi/  musicxml/
  mt-synth/src/       wavetable/  oscillator/  envelope/  voice/  voice_pool/  event_queue/  synth/
  mt-synth-wasm/src/  lib.rs (the C ABI only)
  mt-server/src/      wire/  playback/  routes/  main.rs
  mt-cli/src/         render/  midi/  check/  main.rs
web/src/              pianoroll/  audio/  score_picker/  generated/
tests/fixtures/       kern/  musicxml/  audio/  LICENSES.md
fuzz/                 fuzz_targets/ (outside the workspace; needs nightly)
```

---

## 0.1 Workspace skeleton

### Workspace

- The root `Cargo.toml` has:
  - `[workspace]` with `members = ["crates/*", "xtask"]` and `exclude = ["fuzz"]`;
  - `[workspace.package]` with `edition = "2024"` and the license;
  - `[workspace.dependencies]`, empty: there are no third-party crates unless the project owner approves one
    (docs/dependencies.md).
- `rust-toolchain.toml`: an exact release (`channel = "1.100.0"`), components `rustfmt` and `clippy`, target
  `wasm32-unknown-unknown`. `rust-version` in `Cargo.toml` names the same release.
- `.cargo/config.toml` sets `[alias] xtask = "run --package xtask --"`.
- Crates created now: `mt-core`, `mt-io`, `mt-synth`, `mt-cli` (bin, hand-written argument parsing), `mt-server` (lib + bin)
  and `xtask`.
  - Each starts with a module doc comment stating its responsibility and the crates it may depend on (docs/workspace.md).
  - Phase 1+ crates are not created yet.

**Lint and format configuration** ([docs/linting.md](../../docs/linting.md))

- `[workspace.lints]` holds the full rustc and clippy list. Every crate has `[lints] workspace = true`.
- `clippy.toml`: the `allow-unwrap-in-tests`, `allow-expect-in-tests`, `allow-panic-in-tests` and
  `allow-indexing-slicing-in-tests` settings, plus the readability thresholds (`too-many-lines-threshold`,
  `too-many-arguments-threshold`, `excessive-nesting-threshold`).
- `rustfmt.toml`: `newline_style = "Unix"`, `style_edition = "2024"`.
- `deny.toml`: advisories, an allow-list of licenses, and a ban on duplicate versions (with recorded exceptions).
- Lint names change between toolchains. Check each configured lint against the installed clippy (`cargo clippy -- -W help`) so
  a misspelled lint isn't silently ignored. Denying `unknown_lints` catches typos in `#![deny(...)]` attributes, but **not** in
  `[workspace.lints]`: see "Departures" below.

**`xtask`** (Rust only; no shell)

- `cargo xtask check` runs these in order and stops at the first failure:
  1. `fmt --check`
  2. `clippy -D warnings`
  3. `test`
  4. `deny check`
  5. the WASM build, once 0.10 lands
  6. the web checks, once 0.12 lands
- If a required tool (`cargo-deny`, the WASM target, `npm`) is missing, it prints the exact install command instead of failing
  obscurely.
- It runs child processes with `std::process::Command` and works with `std::path`. It never assumes a particular shell.

**Repository files:** check `.gitignore` and `.gitattributes` against the new files (the `Cargo.lock`, `target/` and `fuzz/`
entries).

### Acceptance

- [x] `cargo xtask check` passes on the empty workspace.
- [x] `mt-cli --help` and `mt-server --help` run.
- [x] A deliberately bad line (for example an `unwrap()` in library code) fails `cargo xtask check`. Try it, then remove it.
- [x] `unknown_lints` is denied, and every configured lint exists in the installed toolchain. A misspelled lint in
      `[workspace.lints]` fails `cargo xtask check` (see "Departures" below).

### Departures from the plan, found while implementing 0.1

- **`unknown_lints = "deny"` does not catch a typo in `[workspace.lints]`.** Cargo passes those as command-line flags, and
  rustc reports an unknown command-line lint as a plain warning that neither `-D warnings` nor `-D unknown-lints` escalates.
  The `clippy` step in `xtask` therefore fails when clippy's output contains that warning. In-source `#![deny(clippy::typo)]`
  is a hard error.
- **`clippy::redundant_pub_crate` is allowed workspace-wide.** It demands `pub` in private modules, which contradicts both
  `unreachable_pub` (denied) and the `pub(crate)`-by-default rule. The reason is recorded in `Cargo.toml`.
- **`clippy::multiple_crate_versions` is allowed workspace-wide**, because `cargo deny` bans duplicates and records exceptions
  in `deny.toml`.
- **The `no_std` lints are denied in `mt-synth/src/lib.rs`, not in the workspace table**, because they would flag every `std`
  crate.
- **`unsafe_code` is `deny`, not `forbid`.** `forbid` cannot be overridden locally, so step 0.10's `mt-synth-wasm` would have
  had to opt out of every workspace lint. The one crate with `unsafe` would then have been the least checked. Instead it keeps
  `[lints] workspace = true` and states `#![expect(unsafe_code, reason = "…")]` at its root. `#[allow]` is denied, so no other
  crate can opt out quietly.
- **The toolchain is pinned to an exact release** (`1.100.0`), and `rust-version` matches it. The first version of 0.1 used
  `stable` with MSRV 1.85. But the workspace denies whole clippy groups, so each new release could turn old commits red, and
  1.85 was never tested. Upgrades are their own commit (docs/build-and-check.md).
- **`deny.toml` sets `allow-wildcard-paths = true`.** A path dependency between our crates has no version, and
  `wildcards = "deny"` rejected it. This was verified with cargo-deny 0.22.1 by adding `mt-core` as a path dependency of
  `mt-io` in a throwaway copy. Without the setting, step 0.4 or 0.6 would have failed `cargo deny check`.
- **No license is set.** None has been chosen, so `[workspace.package]` has `publish = false` and `deny.toml` ignores private
  crates. Revisit when a license is chosen.
- **`mt-io` has no dependency on `mt-core` yet.** The new `unused_dependencies` cargo lint warns on an unused dependency. Add
  it with the first use.
- **`mt-cli`, `mt-server` and `xtask` parse their arguments by hand, and `xtask` has no error crate.** The project owner made
  "minimal external libraries, invent it ourselves" a hard rule after 0.1 was first committed (docs/dependencies.md), so `clap`
  and `anyhow` were removed. Only `--help` and `--version` exist; `--scores` and `--port` arrive with 0.11.
- **`deny.toml` is the dependency ledger.** `[bans] allow` lists our own crates, so any other crate fails `cargo deny check`.
  Tested with a throwaway dependency. A new workspace crate must be added to that list when it is created.
- `clippy.toml` also sets `doc-valid-idents` for proper names such as MusicXML.
- `rust-toolchain.toml` makes rustup install the pinned release and the wasm target on first use.
- On Windows, building needs the Windows SDK, and Smart App Control blocks freshly built executables. Verification here ran
  under WSL2 (Ubuntu), with `CARGO_TARGET_DIR` on the Linux filesystem.

## 0.2 Pitch and interval

Modules: `mt-core/src/pitch/` (`letter`, `tpc`, `spelled`, `midi`) and `mt-core/src/interval/` (`interval`, `quality`).

### Types

- `Letter` (C…B).
- `Tpc(i32)`, a position on the line of fifths with F = −1, C = 0, G = 1, … The formula is `tpc = base(letter) + 7·alter`. It
  gives the letter and the alteration back exactly.
- `Octave(i8)` in scientific pitch notation. The octave goes with the *letter*, so B♯3 and C4 are different pitches with the
  same MIDI number (60), and C♭4 is MIDI 59.
- `SpelledPitch { tpc, octave }`, with private fields and checked constructors.
- `Interval { steps: i32, semitones: i32 }`: diatonic steps (unison = 0, third = 2) and semitones.
- `MidiNote(u8)`, range 0–127.

### Algebra

- `Interval` is the group ℤ²: `Add`, `Sub`, `Neg` and `ZERO`. Arithmetic is checked, per docs/code-style.md.
- Pitches form an affine space over it: `SpelledPitch − SpelledPitch → Interval`, and
  `SpelledPitch + Interval → Option<SpelledPitch>`. Internally a pitch maps to ℤ² coordinates measured from C0.
- `Interval::fifths() = 7·semitones − 12·steps` is the homomorphism onto the line of fifths (P5 ↦ 1, M2 ↦ 2, A1 ↦ 7, P8 ↦ 0).
- `Interval` also has `quality()` (P/M/m/A^n/d^n), `simple()` (compound reduction) and `inverted()`.
- **Direction is kept.** An interval with negative steps is descending. `simple()` reduces the *magnitude* and keeps the sign:
  `simple(i) = sign(i) · simple(|i|)`, where |i| negates both coordinates when steps < 0. For steps of 0 (unisons), the sign
  comes from the semitones.
  - Applying `rem_euclid` to a descending interval directly is wrong: it turns a descending M3 (−2, −4) into an ascending m6
    (5, 8).
  - The `rem_euclid` reduction applies to |i|: steps mod 7, and the semitones lowered by 12 for each octave removed.
  - P8 reduces to P1. A d8 (7, 11) reduces to (0, −1), a "diminished unison" of magnitude zero steps. That is mathematically
    consistent, and `quality()` reports it as d1.
- **Checked arithmetic makes this a partial group.** ℤ² is a group, but checked `i32` arithmetic is not. The laws hold wherever
  every operation is defined, and the test generators draw from a range where nothing overflows (|steps| ≤ 10⁶).
- `Display` uses ♯/♭/𝄪/𝄫. `FromStr` accepts ASCII (`C#4`, `Bb3`, `Fx5`, `M3`, `d7`).
- `SpelledPitch::to_midi() → Result<MidiNote, _>` is the lossy projection. **There is no inverse.**

### Acceptance

- [x] The in-house property-test harness and ChaCha8 generator exist as their own dependency-free crate (`mt-proptest`; see
  "Dependency policy" below). The generator matches published test vectors (draft-strombergson TC1 for 8 rounds, and the
  20-round block function against its zero-key vector). The crate is in docs/workspace.md and in the `deny.toml` ledger.
  - Design: generators are plain functions over a `Source` that records every draw, and shrinking works on the recorded draw
    sequence, so composite generators shrink without per-type code. Shrunk failures are appended to
    `<crate>/tests/regressions/<property>.txt`, which is committed and replayed first.
- [x] Generators for `Tpc`, `SpelledPitch` and `Interval` live next to their types, behind the `testing` feature
      (`Type::arbitrary`, plus `Interval::arbitrary_musical`).
- [x] Property: associativity, identity, inverses and commutativity of `Interval`.
- [x] Property: `tpc(p + i) = tpc(p) + i.fifths()`; `midi(p + i) = midi(p) + i.semitones` when in range; `(p + i) − p = i`.
- [x] Property: `simple()` is idempotent and odd (`simple(−i) = −simple(i)`); `i.simple() + i.inverted() = P8` for ascending
      simple intervals that are not unisons; `FromStr ∘ Display` is the identity (on musical intervals, see below).
- [x] Known values: F♯4 − C4 = A4; G♭4 − C4 = d5; C5 − B♯4 = d2; C♯4 ≠ D♭4 although their MIDI numbers are equal; the simple
      form of a descending M10 is a descending M3, not an ascending m6.

### Departures from the plan, found while implementing 0.2

- **A unison has no direction.** The plan said a unison takes its sign from its semitones, and also that (0, −1) is a
  diminished unison. Those disagree. Direction here comes from the steps only, so (0, −1) is `d1` and (0, 1) is `A1`; `simple`,
  `quality` and `Display` all agree, and `simple` is still odd and idempotent.
- **`Interval`'s operators return `Option`.** `a + b` is `Option<Interval>` (as `SpelledPitch + Interval` already was in the
  plan), because checked arithmetic cannot return a plain `Interval` on overflow. `SpelledPitch − SpelledPitch` is a plain
  `Interval`: both coordinates stay below about 2³⁰, so it cannot overflow.
- **`Display ∘ FromStr` is tested on musical intervals** (`Interval::arbitrary_musical`: three octaves, within three semitones
  of natural size). A string such as `AAAA…A3` for an interval with millions of surplus semitones is correct but absurdly long.
  The group laws use the wide generator.
- **`FromStr` does not accept `-` as a flat** (kern's convention), because `-` is the sign of a descending interval and of a
  negative octave (`C-1`). Kern's own accidentals belong to the kern parser (0.6).
- **`mt-core` has an optional dependency on `mt-proptest`** (feature `testing`) and a dev-dependency on it. docs/workspace.md
  says so.

## 0.3 Time and meter

Modules: `mt-core/src/time/` and `mt-core/src/meter/` (`time_signature`, `hierarchy`, `measure`).

### Time types

- `Rational` is our own exact fraction over `i64`, always in lowest terms with a positive denominator. Every operation is
  checked and returns `None` on overflow; nothing panics. This replaces the `num-rational` crate (docs/dependencies.md).
- `Time(Rational)` is a position in whole notes, where 0 is the start of the first notated event (the start of the pickup, if
  there is one).
- `Duration(Rational)` is ≥ 0, enforced by its constructor.
- `Time + Duration → Option<Time>`, and `Time::duration_since(Time) → Option<Duration>`.
- Importers also bound denominators, rejecting anything over 2²⁰.

### Meter

- `TimeSignature { numerator, denominator }` is the notated signature. A denominator that isn't a power of two is a typed
  `Unsupported` error for now.
- `Meter` is the hierarchy: `levels: Vec<Duration>` from the measure down to the 16th, each level dividing the one above it.
  - Simple meters split the beat in two.
  - Compound meters (numerator 6, 9 or 12) have a dotted beat: in 6/8 the levels are 3/4 → 3/8 → 1/8 → 1/16.
- `Meter::weight(offset_in_measure) → u8` is the number of grid levels that contain the offset. This is the metric grid of
  Lerdahl & Jackendoff (*GTTM*, 1983), which Temperley's meter model also uses.

### Measures

- `Measure` is one **measure unit**, the stretch between two barlines. It has:
  - `index: MeasureIndex`, a 0-based count of every unit.
  - `number: MeasureNumber`, the notated bar number. Several units can share one number.
  - `start: Time`, `nominal: Duration`, `actual: Duration`.
  - `barline: Barline` (regular, double, final, repeat-start, repeat-end, repeat-both).
  - This is DCML's distinction between `mc` (unit) and `mn` (notated number).
- **Numbering rule.**
  - A pickup before the first numbered barline gets number 0, as DCML, music21 and MusicXML's `implicit="yes"` measures do.
  - A unit that starts at an *unnumbered* barline, such as a repeat sign in the middle of a bar, keeps the number of the bar it
    continues.
- **Incomplete measures are not only first and last.** The real case that motivated this is `chor001.krn` (3/4, checked against
  craigsapp/bach-370-chorales on 2026-11-24):
  - The piece starts with a 1-beat pickup (number 0).
  - Notated bar 7 is split by the repeat sign `=:|!`. Two beats come before it: unit "7a", which closes section A and
    complements the pickup when A repeats. One beat comes after it: unit "7b", number 7, the upbeat into section B, before
    `=8`.
  - The final bar 21 has 2 beats and complements 7b.
- So validation accepts `actual < nominal` at the start, at the end, and next to repeat or section barlines. Anywhere else it's
  a violation. `actual > nominal` is always a violation.
- Validation also checks that the units sharing one number add up to at most `nominal`.

### Acceptance

- [x] Property: `Rational` field laws (associativity, commutativity, distributivity, inverses) wherever the checked operations
      succeed; results are always in lowest terms; nothing panics on any input, including `i64::MIN`.
- [x] Property: a tuplet of n notes of value d/n sums to exactly d, for any n and d; `Time` and `Duration` arithmetic never
      panics (it returns `None` on overflow).
- [x] Metric weights for 2/2, 3/4, 4/4, 6/8 and 9/8 match hand-computed grids.
- [x] Property: every level of a generated `Meter` divides the level above it.
- [x] Validation tests for a pickup, a bar split by a mid-bar repeat sign (two units, one number, as in `chor001.krn`), a short
      bar in the middle (a violation) and an overfull bar (a violation).

### Departures from the plan, found while implementing 0.3

- **`Meter` has a half-measure level in 4/4 and 4/2** (levels 1 → 1/2 → 1/4 → 1/8 → 1/16), so the strong beats 1 and 3 outweigh
  2 and 4, as in GTTM's grid. Other simple meters have only the measure and the beat, and the beat then splits in two down to
  the 16th. The plan did not say; the hand-computed grids in the tests record the choice.
- **`TimeSignature` is limited to numerators 1–255 and power-of-two denominators up to 128.** That makes every level an exact
  whole number of 128th notes, so building a `Meter` cannot fail.
- **`Measure::new` takes a `MeasureLengths { nominal, actual }`**, because clippy's argument limit (5) would otherwise be
  exceeded.
- **`MeasureViolation::NumberOverfull` only fires for two or more units sharing a number.** A single overfull unit is already
  `Overfull`.
- **The numbering rule is applied by the importers (0.6, 0.8), not here.** `Measure` stores the numbers it is given, and
  `validate_measures` checks index, contiguity, short and overfull units and shared numbers.
- `Rational` stays our own, as the plan's dependency table says. The owner may still switch to a math library.

## 0.4 Score IR

Modules: `mt-core/src/key/` (`key_signature`, `mode`) and `mt-core/src/score/` (`part`, `event`, `builder`, `validation`,
`sounding`, `expansion`).

### Structure

`Score` contains:

- `metadata`: title, composer, catalog number such as BWV, and the raw reference records.
- `measures`, a single global timeline of measures.
- `meter_changes`.
- `parts: Vec<Part>`.
- `key_annotations`.
- `expansions`.

`Part { name, abbreviation, staves: Vec<Staff>, voices: Vec<Voice> }`.

- **Voices belong to parts, not staves.** Each event carries its `StaffId`, so a voice that crosses staves (piano music) is
  representable. This keeps voices, staves and parts as three separate things (docs/domain-model.md).
- `Staff` holds its clef, key-signature and **transposition** timelines. Key signatures are per staff, because transposing
  instruments differ.
- **Pitches are written pitches.** A `Transposition` is a spelled `Interval` from written to sounding pitch (B♭ clarinet: M2
  down, (−1, −2)). It comes from MusicXML `<transpose>` (`diatonic`, `chromatic`, `octave-change`), which by the MusicXML spec
  "represents what must be added to a written pitch to get a correct sounding pitch". Kern's `*ITr…` / `*Tr…` records are
  `Unsupported` in Phase 0. Kern corpora are normally encoded at sounding pitch, and the chorales never use them. Their sign
  convention gets checked against the Humdrum reference before they are supported. The sounding pitch is written +
  transposition, an exact spelled operation, and every analysis or playback view uses it (docs/domain-model.md).
- **An octave clef is not a transposition.** It changes only how the staff is displayed. Kern writes the tenor of `chor001.krn`
  (`*clefGv2`) at sounding pitch. The kern-vs-MusicXML twin test (0.8) checks that our MusicXML reading of an octave clef
  agrees.
- A `Voice` has a **span**: the times in which it exists. A kern sub-spine exists from its `*^` to its `*v`, and a MusicXML
  voice exists wherever it has events. Gaps inside a span are allowed when the source marks them: a MusicXML `<forward>`, or an
  invisible kern rest. A voice does not have to fill every measure of the piece.

### Events

- An `Event` has `id`, `onset`, `duration`, `staff`, `fermata: bool`, `grace: bool` and a `kind`.
- `kind` is either `Notes(Vec<Note>)` (a chord is one event) or `Rest { visible }`.
- A `Note` has `id: NoteId`, `pitch: SpelledPitch` and `tie: { from_prev, to_next }`.
- Fermatas are kept from the start, because they mark the chorales' phrase endings and Phase 2's cadence models will need them.

### Keys

- `KeySignature(i8)` is a count of fifths. Non-standard signatures (`*k[b-e-f#]`) are `Unsupported` for now.
- `Key { tonic: Tpc, mode: Mode }`. `Mode` covers major, minor and the church modes (some chorales are modal).
- A key designation in the source (kern `*G:`) is stored as `KeyAnnotation { at, key, source: Editorial }`.
  **It is the encoder's opinion, never ground truth for evaluation.**

### Repeats

- Kern expansion lists (`*>[A,A,B]`, `*>norep[A,B]`) and section labels are recorded as `Expansion { name, sections }`.
- `unfold(&Score, &Expansion) → Result<Score>` produces the played order.
- MusicXML repeat barlines are recorded but not unfolded in Phase 0.

### Construction

- `ScoreBuilder` is the only way to make a `Score`. `build()` returns `Result<Score, Vec<Violation>>` and checks that:
  - events within a voice are sorted and don't overlap. A grace note has zero duration and sorts before the main note at the
    same onset;
  - inside its span, each voice accounts for every measure: by events, rests or explicit gaps. Outside its span it has nothing;
  - notes crossing a barline are tied;
  - ties match;
  - measures pass the 0.3 rules.
- `Score`'s fields are private. This is parse, don't validate: once a `Score` exists, it is valid.

### Sounding view

- `sounding_notes(&Score) → Result<Vec<SoundingNote>, TieError>` merges tie chains into one sounding note, at sounding pitch
  (written + the staff's transposition). Each sounding note keeps `notes: Vec<NoteId>` back to its notated notes, plus part,
  voice and fermata.
- A tie must join notes with the same *spelled* pitch in the same voice. A tie between enharmonics or across voices is a typed
  error with the measure and voice. Step 0.13 shows whether real data needs anything more lenient.
- Grace notes stay in the notated view, but in Phase 0 they're left out of the sounding view and of the measure sums.

### Acceptance

- [x] A generator (in-house harness, `testing` feature) produces valid scores via the builder, for use by later steps. It
      includes voices with partial spans and staves with transpositions.
- [x] Property: every score the builder accepts passes `validate()`. Sounding notes preserve total sounding duration per voice
      and never overlap within a voice (a voice's chord notes sound together by design, so the property is checked per voice
      and pitch).
- [x] Tie chains across barlines, chords with some notes tied, and an enharmonic tie (an error) are tested.
- [x] A voice that exists for only two beats of a measure (a sub-spine) is accepted. A gap with no rest and no explicit gap
      inside a span is a violation.
- [x] A B♭-clarinet staff (transposition (−1, −2)): written D5 sounds as C5, and written F♯4 sounds as E4 (not F♭4). Its
      written key signature of two sharps corresponds to concert C major.
- [x] Every `Violation` variant has a test that triggers it.
- [x] A unison between two voices stays two sounding notes.
- [x] `unfold` with `[A,A,B]` repeats section A's events with shifted onsets.

### Departures from the plan, found while implementing 0.4

- **`Score` has `sections: Vec<Section>`** (label, start, end) next to `expansions`. `unfold` needs the extent of each section,
  and an expansion alone is only a list of labels. An `Expansion` is `{ name, order }`.
- **A unfolded score has no sections or expansions of its own**, and keeps the *notated* bar numbers, so bars repeat (1, 1, 2).
  `validate_measures` therefore treats a run of units with one number as a split bar only when every unit in it is short; a run
  containing a whole measure is a bar played again. Ties that lose their partner at a jump are cleared (the two notes sound
  separately).
- **All staves of a part share one transposition in the generator.** Per-staff transpositions are still allowed by the IR, but
  a tie chain takes the pitch of its first event's staff, so a voice that crosses staves with different transpositions would be
  inconsistent. Phase 0 does not need that case; `sounding_notes` does not reject it.
- **The builder checks that a tie has *a* partner in the adjacent event; `sounding_notes` checks that it is the same spelled
  pitch.** An enharmonic tie, or a tie across voices, passes the builder and is a typed `TieError` (bar, voice, pitch) in the
  sounding view, as the plan said. Step 0.13 shows whether real data needs anything more lenient.
- **`SpelledPitch::transposed` and `interval_from`** are the named forms of `+` and `−` (clippy's arithmetic lint rejects the
  operators on library types).
- `Staff` has public timeline fields (`clefs`, `key_signatures`, `transpositions`), since they carry no invariant beyond their
  own ordering.

## 0.5 Tempo map and piano roll

Module: `mt-core/src/performance/` (`seconds`, `tempo_map`, `options`, `piano_roll`).

### Tempo map

- `Seconds(f64)` is finite and ≥ 0. This is the first place floating point appears, and only on the performance side.
- `TempoMap { segments: Vec<(Time, QuarterBpm)> }` is piecewise constant.
- `seconds_at(Time) → Seconds` integrates exactly in rationals and converts to `f64` once at the end. The conversion is
  monotone and one way only.

### Performance options

- `PerformanceOptions { default_bpm: 80, fermata_stretch: 1.0, velocity: 80, expansion: Option<name> }`.
- A fermata stretch is implemented as a local tempo segment over the fermata's span. That way the tempo map is the only route
  from score time to seconds.

### Piano roll

- `PianoRoll` has `notes`, `measures` (start in seconds and number), `voices` (id, part name), and `duration`.
- A `RollNote` has `midi`, `start`, `end`, `velocity`, `part`, `voice` and `source`.
  - `source` is `Notated(Vec<NoteId>)` when the note comes from a score, or `Performance` when it comes from MIDI import.
  - Notes are keyed by `source`, so later overlays can link back to the score.

### Acceptance

- [x] Property: the exact (rational) seconds increase strictly with time, for any tempo map with positive tempos. After
      conversion, `seconds_at` is monotone non-decreasing. It is not strictly increasing, because two distinct rationals can
      round to the same `f64`.
- [x] Property: the piano roll has one note per sounding note of positive duration, with `start ≤ end` after conversion and
      `start < end` in exact seconds.
- [x] A tempo change mid-piece, and a fermata stretch that shifts later onsets, give hand-computed seconds.
- [x] A unison between two voices gives two roll notes.

### Departures from the plan, found while implementing 0.5

- **The score stores tempo markings** (`Score::tempo_changes`, `TempoChange { at, bpm }`, and `ScoreBuilder::tempo_change`),
  which 0.4 did not have. Kern's `*MM` (0.6) and MusicXML's `sound tempo` (0.8) need somewhere to go. `unfold` carries them,
  repeating the tempo in force at the start of a repeated section.
- **`QuarterBpm` is an exact positive `Rational`**, in `mt_core::time`, and `fermata_stretch` is a `Rational` too (the plan
  said `1.0`). Everything stays exact until the one conversion to seconds.
- **`PerformanceOptions` gained `override_bpm: Option<QuarterBpm>`**, for `mt-cli render --bpm`. `default_bpm` (80) applies
  only where the score has no marking.
- **The rational → `f64` conversion is our own and correctly rounded** (integer arithmetic, then one rounding to 53 bits with
  round-half-even). `as` casts are denied, and two separate `f64` conversions followed by a division would not be monotone for
  very close values. Property-tested for monotonicity and against hardware division where both operands are exact.
- **`seconds_at` returns `Option<Seconds>`** (`None` on rational overflow) rather than `Seconds`.
- **`RollNote` has a `voice: RollVoiceId` and the part index**; `PianoRoll::voices` lists `(id, part index, part name)`. Voice
  ids are positions, so MIDI import (0.7) can number (track, channel) pairs the same way. `PianoRoll::new` and `RollNote::new`
  are public for that.

## 0.6 `**kern` parser

Module: `mt-io/src/kern/`, split by feature: `record` (record types), `spine` (spine paths), `token` (kern tokens),
`interpretation`, `to_score` (mapping onto the IR) and `error`.

**`record` and `spine`: the Humdrum spine engine**

- Input is `&[u8]`, decoded explicitly (docs/data.md):
  - Valid UTF-8 is read as UTF-8, after skipping a BOM. Anything else is read as ISO-8859-1, with a warning, because older
    Humdrum files use it.
  - The two copies of `chor001.krn` differ: the `main` branch writes umlauts as `&auml;`, while the older `master` copy has
    literal umlauts.
- Both `\n` and `\r\n` are accepted, because downloaded corpora may have either.
- Record types: `!!!KEY: value` reference records, `!!` global and `!` local comments, `*` interpretations, `=` barlines, and
  data.
- HTML character entities in reference records (`&auml;`, `&ouml;`, `&uuml;`, `&szlig;`, `&amp;`, …) are decoded from a fixed
  table. An unknown entity is kept verbatim, with a warning. Reference records are kept raw as well, because the license and
  edition records (`!!!YEC`, `!!!YEM`, `!!!EED`, `!!!YOR`) are provenance.
- Tab-separated fields, with spine-path tracking through `*^` (split), `*v` (join adjacent), `*x` (exchange), `*+` (add) and
  `*-` (terminate). `.` is a null token.
- Non-`**kern` spines (`**dynam`, `**text`, `**fb`, `**harm`) are tracked for structure and their content ignored. `**harm` and
  `**fb` will matter in Phase 2.

**`token`: kern tokens**

- **Durations:** reciprocal values with dots (`4`, `4.`, `8..`), `0` (breve) and `00` (long), and rationals (`3%2` = 2/3 of a
  whole note).
- **Pitch:** `c` = C4, `cc` = C5, `C` = C3, `CC` = C2. Accidentals are `#`, `##`, `-`, `--`; `n` is an explicit natural.
- **Other tokens:**
  - `r` is a rest.
  - Ties are `[`, `_` and `]`.
  - `;` is a fermata.
  - `q` and `Q` are grace notes.
  - Space-separated subtokens form a chord.
- Beams, slurs, phrase marks, stems, articulations and editorial marks are accepted and ignored. `y` (invisible) makes a rest
  invisible.

**`interpretation`**

- Interpretations handled: `*M3/4`, `*k[f#]`, `*G:` / `*g:` / `*d:dor`, `*MM100`, `*clef…`, `*I"Name`, `*I'abbr`, `*Ivox`,
  `*staffN`, `*partN`, `*>[…]`, `*>norep[…]`, `*>Label`.
- Barlines: `=`, `=N`, `==`, `=:|!`, `=!|:`, `=:|!|:`. Every barline starts a new measure unit. Only a numbered one starts a
  new bar number (0.3's numbering rule).
- Unknown interpretations go into `ParseReport.warnings`. They are not errors.
- An interpretation that would change what the notes *mean* is not "unknown": it is a typed `Unsupported` error, never a
  warning. This covers transpositions (`*ITr…`, `*Tr…`) and non-standard key signatures.

**`to_score`: mapping spines to the IR**

- Each initial `**kern` spine is a staff. `*partN` / `*staffN` group staves into parts; without them, each spine is its own
  part.
- **Kern lists spines from the bottom staff up** (`chor001.krn` goes bass, tenor, alto, soprano). The parts are reversed into
  top-down score order.
- Sub-spines created by `*^` become additional voices of that staff's part, numbered left to right (layer 1 = leftmost, as
  Verovio does).
- Notes before the first numbered barline form the pickup (number 0), if they're shorter than a full measure. After a mid-bar
  repeat sign, the remaining notes up to the next numbered barline form a unit that keeps the current bar number
  (`chor001.krn`, bar 7, see 0.3).

**`error`**

- `KernError { line, field, kind }` with messages like `line 42, field 3: tie end "]" on C♯4 has no open tie in this voice`.
- The parser is total: every loop advances through the input, and all rational arithmetic is checked (0.3).

### Fixtures

- In `tests/fixtures/kern/`, written by us, CC0, and listed in `tests/fixtures/LICENSES.md`.
  - Each fixture is original music, or our own encoding of a public-domain printed edition. `LICENSES.md` names that edition.
  - Never transcribe a fixture from the CC BY-NC-SA chorale encodings in `data/` (docs/data.md).
- The fixtures:
  - `pickup_repeat.krn`: anacrusis, a bar split by a mid-bar repeat sign (as in `chor001.krn`), expansion labels.
  - `spine_split.krn`
  - `ties_chords.krn`
  - `tuplets.krn` (`12`, `3%2`)
  - `accidentals.krn` (double accidentals, B♯/C♭ across octaves)
  - `fermatas_grace.krn`
  - `latin1_entities.krn`: ISO-8859-1 bytes and `&auml;` entities in reference records. Our own text, CC0.

### Acceptance

- [x] Each submodule has unit tests for its own grammar: the spine engine on spine-only inputs, the token parser on tokens
      alone.
- [x] Property: the token parser round-trips with a token printer (`parse ∘ print = id`) on generated tokens.
- [x] Property: a generated `Score` (from 0.4's generator), printed as kern by a test-only writer and parsed again, gives back
      the same score. The generator is `try_arbitrary_notation_score`, restricted to what kern can express (see below).
- [x] Each fixture has a test asserting its full expected IR.
- [x] Property: the parser never panics on arbitrary bytes, or on fixtures with lines mutated, and terminates within a bound on
      work proportional to input size (a 2,000-bar file parses in one pass; every loop advances through the input).
- [x] Each fixture, converted to CRLF **at test time** (never committed; see `.gitattributes`), parses to the same IR as the LF
      original.
- [x] `fuzz/fuzz_targets/kern_parse.rs` builds (`cargo +nightly fuzz build`, under WSL or Linux), with the fixtures as its seed
      corpus. `libfuzzer-sys` is approved (docs/dependencies.md). The never-panic property above still carries the guarantee on
      every platform. Verified under WSL with nightly 2026-11-24 and cargo-fuzz 0.13.2, which the project owner approved
      installing; a 30-second run (71,449 executions) over the fixtures found no crash.

### Departures from the plan, found while implementing 0.6

- **Real bugs found by the round-trip property:** after a `*v` removes the earliest-finishing column, the clock must advance to
  the remaining columns' next onset; and kern can start a sub-spine only at a time where a line exists (the new spine starts at
  the *next line's* time), so the generator starts a sub-voice only at a note boundary of its part's main voice. A run of
  adjacent `*v` fields joins them all into one spine (Humdrum's rule), so the test writer joins one part per line.
- **Notation-shaped generator.** `mt_core::score::try_arbitrary_notation_score` (one staff per part, no transposition, no gaps,
  first voice spans the piece, one optional sub-voice) is what every notation format can express. 0.7 and 0.8 reuse it.
- **Bars whose length differs from the time signature** are real music in some editions (`chor130.krn` has an eight-beat bar in
  4/4 and a two-beat bar, both marked in the file by `!! 8 beats in this measure`). A unit longer than the time signature, or a
  short unit between two ordinary barlines, takes its own length as its nominal length, with a warning. Pickups, last bars and
  bars next to repeat or section barlines keep the time signature's length, so `validate_measures` still catches those
  mistakes. Fixture: `irregular_bars.krn`.
- **A data line whose fields are all `.` is ignored with a warning** (`chor177.krn` has one). Fixture-level test:
  `errors_name_the_line_and_field`.
- **A quick pre-check of the corpus** (a throwaway test, since removed) parsed 370 of 370 `data/bach-370-chorales` files after
  those two fixes. 0.13 still owns the full check (sounding notes, piano roll, MIDI round trip) and its acceptance.
- **`*MM100` is read as quarter notes per minute.** Section labels `*>A` become `Section`s running to the next label;
  `*>[A,A,B]` and `*>norep[A,B]` become expansions named `default` and `norep`.
- **`Metadata::reference_records` holds the raw values.** The title (`OTL…` or `title`), composer (`COM`) and catalog number
  (`SCT`) are entity-decoded; an unknown entity is kept verbatim with a warning.
- **`latin1_entities.krn` is committed as UTF-8**, since the Write tool cannot make invalid UTF-8; the test turns it into
  ISO-8859-1 bytes at run time, as it does for CRLF.
- **Tie checks happen in the parser too**, with line and field, because the builder's `UnmatchedTie` has no line numbers.

## 0.7 MIDI

Module: `mt-io/src/midi/` (`export`, `import`).

**Export: `Score → SMF`**

- Uses PPQ 960 (= 2⁶·3·5). Ticks come straight from rational time.
- An onset that can't be represented at that resolution (a septuplet, for example) is rounded, and the rounding is reported,
  not hidden.
- Format 1: track 0 holds tempo, time-signature and key-signature meta events; one track and one channel per part, with the
  part name as the track name.
- **Channel 10 (index 9) is skipped.** General MIDI reserves it for percussion, so a part there would play as drums. That
  leaves 15 channels, and a score with more than 15 parts is a typed `Unsupported` error in Phase 0.
- Note numbers come from *sounding* pitch (0.4).
- The SMF key-signature meta event needs a major/minor flag. It comes from an editorial key annotation if there is one, and is
  otherwise major. That makes the export lossy, and the loss is documented.

**Import: `SMF → PianoRoll` only**

- Pairs note-ons with note-offs first-in-first-out per (track, channel, pitch), and treats a note-on with velocity 0 as a
  note-off.
- Reads tempo changes, and supports formats 0 and 1. SMPTE time division is `Unsupported`.
- Note-ons that are never closed are ended at the end of the track, with a warning.
- Voices are (track, channel) pairs.
- **There is no spelling.** The MIDI → spelled direction is the job of Phase 2's L0 model.

### Acceptance

- [x] Property: for generated scores, `Score → SMF → PianoRoll` matches `Score → PianoRoll` (same pitches and order, onsets
      within one tick). Checked over `arbitrary_score` with the default tempo, and over `arbitrary_notation_score` (tempo
      markings) with `fermata_stretch = 2`, so stretched fermata tempos go through the tempo events too. The tolerance is two
      ticks at the slowest generated tempo (export and import each round once).
- [x] Property: import never panics on arbitrary bytes, including declared chunk lengths larger than the input, and on exported
      files with bytes overwritten.
- [x] Unit tests: running status, a velocity-0 note-off, overlapping notes on the same pitch, the same pitch on two channels, a
      note-on that is never closed, and export that never uses channel index 9.
- [x] A fuzz target for import builds (`fuzz/fuzz_targets/midi_import.rs`; 807,543 executions in 30 s under WSL found no
      crash).

### Departures from the plan, found while implementing 0.7

- **`mt_core::performance::Performance`** (new) holds the played score, its sounding notes and the tempo map.
  `PianoRoll::from_score` and the MIDI exporter both use it, so a fermata stretch becomes tempo events in the SMF and both
  views place notes alike.
- **The round-trip compares notes by start and end times per (part, key), not as pairs.** Two same-pitch notes of one part, one
  nested inside the other, are paired differently by first-in-first-out on one channel: MIDI cannot say which ends first.
  Onsets, ends and pitches all still match within the tolerance.
- **An exported file's track 0 is the conductor**, so an imported voice's `part` is the track index and part *n* of the score
  is track *n* + 1.
- **Imported piano rolls get measures** from the time-signature events (4/4 where there are none) up to the last note, which
  the plan did not ask for but the roll display needs.
- A note-off with no note-on is ignored with a warning, and a data byte with its top bit set is an `InvalidEvent`. System
  messages other than sysex are an error (none appear in files this project writes).

## 0.8 MusicXML import

Module: `mt-io/src/musicxml/` (`archive` for `.mxl`, `reader` for streaming XML, `to_score`).

### Inputs

- `score-partwise` only. `score-timewise` is `Unsupported`.
- `.musicxml` / `.xml`, and `.mxl` (ZIP, via `META-INF/container.xml`).
- Parsed by our own streaming XML reader (docs/dependencies.md). The ZIP container of `.mxl` is read with the approved `zip`
  crate, in one archive module of `mt-io` that exposes only "the bytes of the root file". Our code enforces the limits of
  docs/data.md around it: entry count, declared size, total decompressed size, and a bounded reader.

**Untrusted input** (docs/data.md)

- Encoding: UTF-8, with or without a BOM, or UTF-16 with a BOM. Anything else is `Unsupported`. Some Finale exports are UTF-16.
- A `<!DOCTYPE>` is skipped, and its external DTD is never fetched. An internal subset that declares entities is rejected. Only
  `&lt; &gt; &amp; &quot; &apos;` and numeric character references are decoded. This rules out external-entity and
  entity-expansion attacks.
- `.mxl` is read in memory and never extracted, so entry names cannot traverse paths. It is rejected over 1,024 entries, or
  over 64 MiB decompressed in total, or if an entry inflates past its declared size.

### Elements handled

- From `part-list`: part names.
- `measure`: `number`, and `implicit="yes"` for a pickup. MusicXML's `number` is a token, not an integer, and can be `"12a"` or
  `"X1"`. In Phase 0 a value that is not a non-negative integer is `Unsupported`. An `implicit` measure that continues a split
  bar takes the number of the bar it continues (0.3).
- `attributes`:
  - `divisions`;
  - `key` (`fifths`, `mode`);
  - `time` (`senza-misura` is `Unsupported`);
  - `clef` and `staves`. `clef-octave-change` is display-only (0.4);
  - **`transpose`** (`diatonic`, `chromatic`, `octave-change`, optional `number` for one staff), which becomes the staff's
    `Transposition`. `double` is `Unsupported`.
- `note`:
  - `pitch` (`step`, `alter`, `octave`). A fractional `alter` is `Unsupported`.
  - `rest`, `chord`, `voice` and `staff`.
  - `duration`, which becomes the rational `duration / (4·divisions)`.
  - `tie` (sound), `grace`, and `notations/fermata`.
  - `cue` notes are skipped.
- `backup` and `forward` move the cursor; `barline` repeats; `sound tempo`.

**Voice mapping:** a MusicXML voice number is per part and can cross staves. That maps directly onto 0.4's design (voices in
parts, staff on each event).

### Acceptance

- [x] Each kern fixture in 0.6 has a hand-written MusicXML twin in `tests/fixtures/musicxml/`. Both import to the same IR after
      normalization (measures, meter, key signatures, sounding notes; ids ignored). Seven of the eight do;
      `latin1_entities.krn` tests reference-record decoding, which MusicXML does not have, so it has no twin.
- [x] An `.mxl` copy of one fixture imports to the same IR as its `.musicxml` original. The `.mxl` is built at test time
      (entries written as deflate stored blocks), not committed.
- [x] Unit tests for the `backup`/`forward` cursor, for a voice that crosses staves, and for a `<forward>` gap inside a voice's
      span.
- [x] A hand-written B♭-clarinet fixture with `<transpose>` gives the same *sounding* notes as a concert-pitch twin. Written D5
      sounds as C5 and written F♯4 as E4, and the written key of two sharps is concert C major.
- [x] Hostile-input tests: an external DTD is never fetched (it is skipped, and no code can fetch); an entity declaration is
      rejected; a UTF-16 file parses; a ZIP whose entry inflates past its declared size, or past the total limit, or has too
      many entries, is rejected (`archive` unit tests, which can use small limits).
- [x] Property: import never panics on arbitrary bytes, or on fixtures with elements mutated. A fuzz target builds
      (`musicxml_import`; 332,399 executions in 40 s under WSL found no crash).

### Departures from the plan, found while implementing 0.8

- **`zip` 9.8.2 is the first third-party dependency.** Approved by the owner on 2026-11-25. It is used with
  `default-features = false` and `deflate-flate2-zlib-rs` only: decompression, no encryption, no other codecs and no compressor
  (the `deflate` feature would have pulled in `zopfli`). It brings about 30 crates, including the target-specific ones (Unix,
  Windows, wasm32), all recorded in the `deny.toml` ledger. Its licenses (MIT, Apache-2.0, Zlib, Unicode-3.0) are in the allow
  list, and one `skip` records that `syn` 2 and `syn` 3 are both present (build-time proc-macro helpers). `Cargo.toml` pins it
  in `[workspace.dependencies]` with the approval comment.
- **The XML reader builds a small element tree** (iteratively, with a depth limit of 256) rather than streaming events. It is
  simpler to map, and the input is bounded by the file size.
- **Voices are runs.** A MusicXML voice number that is absent for a stretch becomes two voices of the IR, each with a
  contiguous span. `<forward>` becomes an explicit gap and is part of the run.
- **Measure rules match the kern importer**: a bar longer than the signature, or a short bar between ordinary barlines, takes
  its own length with a warning; an implicit first measure is bar 0; an implicit measure after a short one keeps its number;
  the last barline is `Final`.
- **Parts must have the same number of measures**; each unit is as long as the longest of that measure in any part.

## 0.9 Synth port

Modules: `mt-synth/src/` (`wavetable`, `oscillator`, `envelope`, `voice`, `voice_pool`, `event_queue`, `synth`), plus
`mt-server/src/playback/` and `mt-cli/src/render/`.

### Crate setup

- `mt-synth` is `#![no_std]` + `alloc`, and uses the approved `libm` crate for `sin` (docs/dependencies.md). `sin` is used only
  when tables are built, never in `render`.
- It denies `clippy::indexing_slicing` and `clippy::panic`, and also the `no_std` lints (`std_instead_of_core` and the others;
  docs/linting.md).

### Modules

| Module | Contents |
|---|---|
| `wavetable` | Harmonic series for sine, triangle, square and saw; band-limited table sets |
| `oscillator` | Phase accumulator, linear interpolation, morphing between shapes (like the TS `getBlendedSample`) |
| `envelope` | Per-sample linear ADSR. Retriggering and release both start from the current level, as the TS version does |
| `voice` | Oscillator + amp envelope + morph envelope with depth + LFO on morph position |
| `voice_pool` | Voice allocation, release and stealing |
| `event_queue` | Fixed-capacity queue of events sorted by frame |
| `synth` | Ties these together: `new`, `schedule`, `render`, mixing |

### Events

- `SynthEvent { frame: u64, kind }`, where `kind` is `NoteOn { key: NoteKey(u32), freq_hz, velocity }`, `NoteOff { key }` or
  `AllOff`.
- **Voices are keyed by a caller-chosen `NoteKey`, not by MIDI number.** The TS `VoicePool` keyed by MIDI note, which would
  merge a unison between two chorale voices into one note.

### Band limiting (fixes the TS behavior)

- Table k holds the shape's harmonics with harmonic *number* ≤ hₖ. For frequency f, use the largest table with hₖ·f ≤ sr/2. For
  f ≥ sr/2 the voice is silent.
- The TS version indexed by *count* of harmonics. With odd harmonics only (square, triangle), that let partials through up to
  about 2× Nyquist, and f > sr/2 gave an index of −1.
- The TS version also kept one table per harmonic count: about 1,200 tables of 1,024 samples per shape for a 20 Hz floor at 48
  kHz, roughly 5 MB per shape. That's too much for a worklet.
- **A table has its own Nyquist limit.** An N-sample table can hold at most N/2 harmonics.
  - The first version of this plan used 2,048-sample tables, with hₖ reaching ~1,200 for a 20 Hz floor. Those tables would
    themselves have aliased, and the TS version's 1,024-sample tables had the same problem.
  - Linear interpolation also needs headroom. It reconstructs the table with a triangle kernel, whose frequency response is
    sinc². So harmonic h leaves images at k·N ± h, attenuated by about (h/N)². After resampling, those images land as aliases.
- **The port uses N = 4,096 samples and caps hₖ at N/8 = 512**, so the top harmonic has at least 8 samples per cycle, and its
  images are about 36 dB below it. hₖ is spaced in thirds of an octave from 1 to 512: 28 tables per shape, ≈ 460 KB per shape
  as `f32`, built at startup.
- **The trade-offs.**
  - In the worst case, the top third-octave of harmonics below Nyquist is missing.
  - Below sr/1,024 (47 Hz at 48 kHz), notes lose harmonics above 512.
  - The lowest chorale bass notes (around C2, 65 Hz) need only ~370 harmonics, so they are unaffected.

### Real-time contract

- `Synth::new(config, sample_rate)` does all the allocation: tables, voices, and a fixed-capacity event queue.
- `schedule()` returns `Err(QueueFull)` rather than growing the queue.
- `render(&mut self, out: &mut [f32])` applies events at their exact sample offsets within the block.
- Mixing: the sum of the voices times the master gain, clamped to [−1, 1].
- Voice stealing takes released voices first, then the oldest voice, with a 2 ms fade-out to avoid clicks.

### Adapter and CLI

- `mt_server::playback::events_for(&PianoRoll) → Vec<PlaybackNote { key, start, end, freq_hz, velocity }>` is defined once, in
  the `mt-server` library. The server sends this list to the browser (0.11), and `mt-cli` depends on `mt-server`'s library to
  reuse it. docs/workspace.md puts this adapter in `mt-server` or `mt-cli`, and allows `mt-cli` to depend on any crate.
- Frequency is 12-TET from MIDI for now. Because the IR keeps spelled pitch, tunings that depend on spelling (such as meantone)
  are possible later.
- `mt-cli render <score> -o out.wav [--bpm N] [--expansion NAME]`: import → `PianoRoll` → playback notes → `SynthEvent`s →
  32-bit float WAV, written by our own WAV writer (`WAVE_FORMAT_IEEE_FLOAT`, little-endian).
- `mt-cli midi <score> -o out.mid`.

### Acceptance

- [x] Property: both band-limit invariants (docs/synth.md), over shape and every f in (0, sr/2):
  - the highest harmonic in the chosen table × f ≤ sr/2;
  - every table's highest harmonic ≤ N/8.
- [x] Alias spectrum tests, using `rustfft` as a dev-dependency of `mt-synth` (approved, docs/dependencies.md; the tests link `std`
  under `cfg(test)`):
  - Render a 5 kHz square at 48 kHz. Energy at the alias frequencies must be below −80 dB relative to the fundamental.
  - Render a 40 Hz saw at 48 kHz. Every spectral peak away from the harmonics of 40 Hz must be below −80 dB relative to the
    fundamental.
  - The estimate behind that bound: the worst single image is the top harmonic (1/512, −54 dB) attenuated by sinc²(7/8) (−34
    dB), so about −88 dB.
  - The images *summed* over all harmonics come to about −65 dB, so the test bounds each peak, not the total.
- [x] Unit tests for each envelope segment, including a retrigger during release.
- [x] Model-based property test of `voice_pool`: random sequences of note-on, note-off and steal agree with a simple reference
      model (no lost notes, unisons kept, the oldest voice is stolen).
- [x] Zero allocation: an integration test with a counting `#[global_allocator]` asserts that `schedule` and `render` allocate
      nothing after `new`.
- [x] Golden audio: a fixed event list renders to a committed reference (`tests/fixtures/audio/*.f32`, little-endian,
      under 100 KB) within a tolerance of 1e-5.
  - Regenerate it with `UPDATE_GOLDEN=1`.
  - Any regeneration must be justified in its commit message (docs/evaluation.md).
- [x] Determinism: the same events and config give bit-identical output on the same platform.
- [x] `mt-cli render` on a fixture produces a WAV, and its duration matches the piano roll.

### Departures from the plan, found while implementing 0.9

- **Real bug found by the alias test: wavetable normalization.** The first version scaled each shape so that its *fullest*
  table peaked at 1. A short partial sum overshoots more than a long one (Gibbs: harmonics 1 and 3 of a square peak about 8%
  above the full series), so the lower tables exceeded ±1, the master clamp clipped them, and a 5 kHz square showed an alias
  comb at −54 dB. Each shape is now scaled by the peak over *all* its tables. The test
  `every_table_has_a_guard_sample_and_none_exceeds_one…` pins this.
- **The WAV writer is `mt_io::wav`**, not in `mt-cli`: WAV is an audio file format, and `mt-io` is where formats live. It
  writes mono, 32-bit float, with a `fact` chunk.
- **`mt_io::import::import_score(file_name, bytes)`** is new. It picks the kern or MusicXML importer by extension and gives one
  error type, so the CLI (and 0.11's server and 0.13's check) share it.
- **The playback adapter's frequency is 12-TET in `f64`** (`mt_server::playback::frequency_hz`), and `PlaybackNote` keys are
  roll positions, so unisons stay separate notes. `mt-cli` turns `PlaybackNote`s into `SynthEvent`s (the server does not depend
  on `mt-synth`).
- **`--bpm` takes a whole number** (`QuarterBpm::from_integer`). Render output is 44.1 kHz mono with one second of tail after
  the last note.
- **The synth's golden file is 8 kHz, 1 s** (32 KB), generated from a chord progression that also exercises a unison and voice
  stealing.
- Verified under WSL2 (Ubuntu): `cargo xtask check` passes (fmt, clippy `-D warnings`, all tests, `cargo deny`).
  `mt-cli render` and `midi` were also run by hand on `pickup_repeat.krn`. The audio was not listened to.

## 0.10 WASM build

Crate: `mt-synth-wasm`, plus `xtask/src/wasm/`.

**A new crate, `mt-synth-wasm`**

- A `cdylib` that depends only on `mt-synth`.
- This is the only crate allowed `unsafe`, because it exports a C ABI.
  - It keeps `[lints] workspace = true`, and states `#![expect(unsafe_code, reason = "C ABI for the AudioWorklet")]` at its
    root (0.1 departures).
  - Exports use edition 2024's `#[unsafe(no_mangle)]`.
  - Every unsafe block carries a `// SAFETY:` comment (`undocumented_unsafe_blocks`).
- After `synth_new`, nothing allocates, so the WASM memory never grows. A growth would detach the worklet's `Float32Array`
  view, so the loader re-creates the view if `memory.buffer` has changed.
- **The layering table in docs/workspace.md is updated in the same commit.** Keeping the FFI out of `mt-synth` keeps that crate
  free of `unsafe` and independent of any target.

**No `wasm-bindgen`**

- `AudioWorkletGlobalScope` has no `fetch` and, in some browsers, no `TextDecoder`, and `wasm-bindgen`'s generated JS assumes
  both.
- A raw C ABI with a hand-written loader of about 50 lines is simpler.
- Exports:
  - `synth_new(sample_rate) → handle`
  - `synth_schedule(handle, key, start_s, end_s, freq, vel) → status`
  - `synth_clear(handle)`
  - `synth_render(handle, frames) → *const f32`, which renders into a preallocated 128-frame buffer.
- The wrapper converts seconds to frames.

### Loading

1. The main thread fetches and compiles the `.wasm`.
2. It passes the `WebAssembly.Module` to the worklet in `processorOptions`. Modules are structured-cloneable.
3. The worklet instantiates it synchronously in its constructor. Table generation happens there, never in `process()`.

### Build

- `cargo xtask wasm` builds with `--release --target wasm32-unknown-unknown`, then copies the module into `web/public/` using
  `std::fs`. There's no npm script and no `cp`.
- That target already aborts on panic. A workspace `panic = "abort"` profile setting is not used, because Cargo profiles are
  workspace-wide and it would change native release builds too.
- Size budget: under 200 KB. Tables are generated at startup, not embedded.

### Acceptance

- [x] The wrapper's logic compiles natively, and its seconds-to-frames conversion and status codes have unit tests.
- [x] `cargo xtask wasm` succeeds, and `cargo xtask check` now includes it.
- [x] The module size is under budget. `xtask` checks it and fails if it's over. (46,960 bytes against 204,800.)
- [x] The layering table in docs/workspace.md includes `mt-synth-wasm`.

### Done (2026-11-25)

- The safe logic is `mt_synth_wasm::engine` (`Engine`, `Status`, `NoteRequest`), and `ffi` is only null checks and pointer
  plumbing. Seconds count from the *next sample to render*, via `Synth::frame_after`, so the loader calls `synth_clear` and
  then schedules the whole piece. A note's on and off events are queued as a pair or not at all, so a full queue cannot leave a
  note sounding forever.
- There is no `synth_free`: a worklet lives as long as its page.
- Not yet verified in a browser: instantiating the module from a worklet is step 0.12's manual check.
- Verified under WSL2 (Ubuntu): `cargo xtask check` passes, including the WASM build.

## 0.11 Server

Crate: `mt-server` (`wire`, `playback`, `routes`), plus `xtask/src/codegen/`.

**Command line:** `mt-server --scores <dir> [--port 3000]`.

**HTTP:** `axum` on `tokio`, chosen by the owner on 2026-11-25 (docs/dependencies.md). `axum` only carries requests to our
handler: the binary (`src/serve/`) turns each request into a plain `Request`, calls the handler on a worker thread
(`spawn_blocking`) and turns the `Response` back. The route handler is our own pure function from a request (method, path,
headers) to a response, so it is tested without a socket. It is local only (docs/agent-layer.md):

- binds `127.0.0.1`, with no option to bind other addresses in Phase 0;
- answers 421 to a `Host` header other than `localhost:<port>` or `127.0.0.1:<port>`, which blocks DNS rebinding;
- accepts `GET` only;
- answers 431 when the request line and headers exceed 16 KiB.

**Attribution** (docs/data.md)

- The scores directory must contain an `ATTRIBUTION.txt`, and the server refuses to start without one. Its text is in every
  `ScoreView`, and the web shell shows it.
- `chor001.krn` names no license, so the license has to come from outside the score file. The repository's `LICENSE.txt` gives
  CC BY-NC-SA 4.0.
- Phase 1's manifest replaces this file with per-file licenses.

### Routes

- `GET /api/scores` lists the `.krn`, `.musicxml` and `.mxl` files as `{ id, title }`, sorted.
- `GET /api/scores/{id}` returns `ScoreView { meta, attribution, roll, playback }`.
  - Only ids from the listing are accepted, so there's no path traversal.
  - Parse errors return 422 with the typed error message.
  - Parsing runs off the connection's critical path, on a worker thread.
- A static fallback serves `web/dist`, again only for paths in a listing built at startup.

### Wire types

- DTOs in `wire` map from `mt-core` types and derive `serde::Serialize` and `ts_rs::TS` (both approved, docs/dependencies.md).
  JSON is written with `serde_json`. `mt-core` knows nothing about serde or JSON.
- `cargo xtask codegen` has `ts-rs` write the TS types to `web/src/generated/`, and checks that the files have LF line endings.
- `cargo xtask check` fails if the files on disk differ from a fresh generation.

### Acceptance

- [x] The mapping from `mt-core` types to wire DTOs has unit tests, and DTOs survive a JSON round trip (property test, with
      `serde_json` parsing).
- [x] Route tests that call the request handler directly, without a socket, against the fixtures directory: listing, a
      successful view with attribution, a 422, a rejected unknown id (including `../` and percent-encoded `..%2f` ids), a
      foreign `Host` (421) and an oversized header (431).
- [x] Property: the route handler never panics on an arbitrary method, path and headers.
- [x] The server refuses to start on a scores directory with no `ATTRIBUTION.txt`.
- [x] `cargo xtask codegen` is idempotent, and its staleness check is part of `cargo xtask check`.

### Done (2026-11-25)

- **Layout.** The library has `wire` (DTOs, mapping, `typescript_declarations`), `playback` (0.9) and `routes` (`guard`, `api`,
  `static_files`, `site`, `percent`, `message`). The binary has `args` and `serve`.
  `routes::handle(&Site, &Request) -> Response` is the pure function; it has no socket and no HTTP types.
- **Ids are file names** (`chor001.krn`), and the listing `title` is the file stem, so the listing does not parse 370 files.
  The title from the file (`Aus meines Herzens Grunde`) is in `ScoreView.meta`.
- **Static files** are listed from `--web` (default `web/dist`) at startup and matched by exact URL path, never decoded or
  joined to a directory. A missing web directory means API only.
- **`Host` is strict:** exactly one `Host` header, `localhost:<port>` or `127.0.0.1:<port>` (name case-insensitive). A request
  with no port in `Host` is refused, so the server cannot run on port 80.
- **431 is checked twice:** `hyper` refuses very large heads on its own (its default buffer is far above 16 KiB), and our guard
  refuses anything over 16 KiB, so the limit is ours and tested without a socket. Request bodies are never read.
- **The round-trip property found a real defect:** `serde_json` without `float_roundtrip` parsed `-1003.0090270812437` one ULP
  off. The feature is on, and docs/dependencies.md says so.
- **`codegen` writes one file, `web/src/generated/wire.ts`**, from `ts-rs`'s `decl()` with `Config::new()` (not `from_env`, so
  the output does not depend on the environment). It is committed. Step 0.12 adds it to the Prettier and ESLint ignores,
  because it is generated text.
- **Dependencies added** (owner's choice of `axum` + `tokio` on 2026-11-25): `axum` 0.8.9 (`http1`, `tokio`), `tokio` 1.54.1
  (`rt-multi-thread`, `net`), `serde`, `serde_json`, `ts-rs` 12.0.1. 40 crates in the ledger. `matchit` (axum's router) is
  `MIT AND BSD-3-Clause`, so `BSD-3-Clause` joined the license allow-list.
- Verified under WSL2 (Ubuntu): `cargo xtask check` passes. The server was also run by hand on `data/bach-370-chorales/kern`
  (curl: listing of 370, `chor001.krn` view of 43,840 bytes in 37.8 s of music, 421 for a foreign `Host`, 404 for `..%2f` ids,
  405 for POST, 431 for a 20 KB header, exit 1 without `ATTRIBUTION.txt`). No browser has loaded it yet (0.12).

## 0.12 Web shell

Directory: `web/`. Stack: Vite + TypeScript, no framework, organized by feature.

**Files** (about 400 lines in total, not counting generated code and tests):

| File | Contents |
|---|---|
| `src/pianoroll/geometry.ts` | Pure: seconds ↔ x, MIDI ↔ y, visible range, hit testing |
| `src/pianoroll/draw.ts` | Thin canvas layer over `geometry`: one color per voice, measure lines with numbers (so the pickup is visible), horizontal scroll, HiDPI scaling |
| `src/audio/transport.ts` | `AudioContext`; compiles the WASM; creates the worklet node; posts the playback notes with the start offset on play; clears on stop |
| `src/audio/synth-worklet.ts` | Instantiates the module; `process()` copies `synth_render`'s output into the output buffer |
| `src/score_picker/` | Lists scores and loads one |
| `src/generated/` | `cargo xtask codegen` output. Never edited by hand |

### Rules

- **TS has no music logic.** It doesn't convert MIDI to frequency, and the only time conversion it does is seconds to pixels.
  Everything else comes from the server.
- The playhead is `ctx.currentTime − t0`, drawn on `requestAnimationFrame`, with auto-scroll.
- The worklet is a separate Vite entry, loaded with `import workletUrl from './synth-worklet.ts?worker&url'` (not `new URL`,
  which Vite would copy without compiling it).
- In dev, Vite proxies `/api` to `localhost:3000`. In production, `mt-server` serves `web/dist`.
- The page is always opened as `http://localhost:<port>`. That is a secure context, which AudioWorklet requires.
- The attribution from `ScoreView` is always visible under the piano roll.

**Tooling** ([docs/linting.md](../../docs/linting.md)). Every tool below is an npm package. The TypeScript toolchain is
approved (docs/dependencies.md), and it is used in `web/` only.

- The strict `tsconfig.json` flags.
- ESLint flat config (`strictTypeChecked`, `stylisticTypeChecked`), with warnings as errors.
- Prettier with `endOfLine: "lf"`.
- Vitest.
- npm scripts call only Node-based tools. `cargo xtask check` runs `tsc`, ESLint, the Prettier check, Vitest and `vite build`
  when `web/` exists.

### Acceptance

- [x] Vitest: `geometry` round trips (x → seconds → x) and hit testing, with property tests that use a small seeded generator
      of our own (`fast-check` is not approved).
- [x] `vite build` bundles the worklet and the WASM correctly. Check the built output, not only dev mode.
- [x] `cargo xtask check` includes the web checks, and they pass.
- [x] Manual check (done by the owner, 2026-11-27): load `chor001.krn` and confirm these:
  - the four voices are colored;
  - bar 1 starts after a one-beat pickup;
  - the repeat is played according to the expansion `[A,A,B]`, and bar 7's one-beat second half leads into bar 8;
  - the attribution is shown;
  - the audio is in sync with the playhead.

### Implemented (2026-11-25); only the manual browser check is open

- **To run it:** `npm ci --prefix web`, `cargo xtask wasm`, `npm --prefix web run build`, then
  `cargo run -p mt-server -- --scores data/bach-370-chorales/kern` and open `http://localhost:3000`. (With
  `npm --prefix web run dev` the page is on 127.0.0.1:5173 and proxies `/api`, but the WASM and the audio need the secure
  `localhost` origin, so use the server's own port for the check.)
- **Layout.** `pianoroll/geometry.ts` (pure) and `draw.ts` (canvas), `audio/synth-engine.ts` (the C ABI in plain TS, no browser
  API), `synth-worklet.ts`, `transport.ts`, `score_picker/{api,picker}.ts`, `main.ts` (about 200 lines of wiring),
  `testing/seeded.ts` (mulberry32, checked against its published one-function reference). Click seeks, the wheel zooms in time
  around the pointer, Shift-wheel or a sideways swipe scrolls, a scrollbar navigates the piece, the playhead scrolls the roll
  once it reaches the middle, the pitch axis is the whole 88-key piano (wider only if a score is), the roll fills the window's
  height, Space plays and stops, and hovering a note shows its voice, pitch and time.
- **The worklet is loaded with `import url from './synth-worklet.ts?worker&url'`, not `new URL(...)`.** Vite copies a `new URL`
  target untouched, so the TypeScript would never be compiled. `?worker&url` bundles it to a plain script (checked in
  `dist/assets/`). The module has no imports, which a test asserts, because a worklet cannot supply any.
- **The server plays the `default` expansion** (kern `*>[A,A,B]`) when the score has one, so repeats are heard and drawn. This
  was missing from 0.11: the manual check below would have shown a score played once. A route test now pins it.
- **The playhead starts at the worklet's `currentTime`** when it handles the `play` message (between render quanta), and the
  output latency is subtracted for display, so the playhead follows what is heard.
- **The synth test runs the real WASM in Node** (`synth-engine.test.ts`): silent before a note, sounding after it at the
  scheduled frame, offsets, stop, unisons, and a refused note. It skips with a message if `web/public/mt_synth.wasm` is
  missing; `cargo xtask check` builds it first.
- **Versions.** TypeScript is pinned to 6.0.3 because typescript-eslint 8.74 supports `<6.1`, and the new native TypeScript 7
  is outside that. Vitest is 4.1.12, not 5: Vitest 5 requires an even Node major and this machine has Node 25. `@types/node` is
  not approved, so the one Node API the tests use (`node:fs`) is declared in `src/testing/node-fs.d.ts`.
- **`cargo xtask check` runs the web checks** (`npm run typecheck`, `lint`, `format:check`, `test`, `build`) after codegen and
  the WASM build. It fails with the install command if `npm` or `web/node_modules` is missing. Under WSL it reaches Windows'
  Node through interop (Node is not installed inside WSL), which works.
- **Not done by me: the manual check.** There is no browser in this environment, and nobody has listened to the audio.
  Everything above was verified by tests, the built output and `curl` against the running server (`/`, the bundle and
  `/mt_synth.wasm` are served with the right content types).

## 0.13 Exit check

Module: `mt-cli/src/check/`.

**`mt-cli check <dir>`** runs, on every score in the directory (in sorted order): parse, build/validate, sounding notes, piano
roll, and the MIDI round trip. It prints counts per error kind and exits non-zero if any score fails.

### Corpus test

- An `#[ignore]`d integration test runs the check over `data/bach-370-chorales/kern/`. If that folder is missing, it skips with
  a message.
- Expect 370 files; there is no `chor150.krn`. That edition omits no. 150 (checked against the repository on 2026-11-24).

**Getting the data:** the README explains the manual steps and states the license (CC BY-NC-SA 4.0, from the repository's
`LICENSE.txt`). Fetch code waits for Phase 1's `mt-corpus`. The steps:

- `git clone https://github.com/craigsapp/bach-370-chorales data/bach-370-chorales`. That checks out the default branch,
  `main`.
- Create `data/bach-370-chorales/kern/ATTRIBUTION.txt` with the text the README gives (0.11).

**Fixing failures:** fix what the check finds. Each fix gets a fixture of our own that reproduces it. The commit message
records the error counts before and after.

### Acceptance

- [x] `mt-cli check data/bach-370-chorales/kern` reports 370 of 370 OK, with zero errors.
- [x] Every bug found has a regression fixture of our own.
- [x] The README's status and getting-started sections are updated.
- [x] The exit criterion is met, Phase 0 is ticked in [plans/README.md](../README.md), and "Current state" moves to Phase 1.
      (The manual browser check of 0.12 was completed by the owner on 2026-11-27.)

### Findings of the exit check (2026-11-25)

- First run: **368 of 370 OK**, 2 errors, both `piano roll: section … does not start and end on barlines` (chor253 section `I`,
  chor272 section `A`).
- Cause: these chorales put `*>A`, `*>A2`, `*>B` inside a bar (the repeat starts at beat 3), and `unfold` only copied whole
  measure units. Fix (`mt-core`, `score/expansion.rs`): a unit that a section boundary cuts is clipped. It keeps its bar
  number, takes its clipped length, and closes with a `Double` barline, as does the unit before a jump into mid-bar, so the
  existing validation (short units next to section barlines) holds unchanged. `UnfoldError::SectionNotOnBarlines` is gone
  because nothing produces it.
- Regression fixture: `tests/fixtures/kern/mid_bar_sections.krn` (original music; no MusicXML twin, since MusicXML has no
  section labels), pinned by `sections_that_start_mid_bar_are_played_with_split_bars`.
- After: **370 of 370 OK** (99,934 notes played with repeats). The `#[ignore]`d corpus test passes under WSL2.
- The check plays each score's `default` expansion, like the server, and its MIDI round trip compares pitches and onsets within
  10 ms.

**Picking from several collections (2026-11-25).** `mt-server --scores [name=]<dir>` can be repeated. Each collection keeps its
own `ATTRIBUTION.txt`, shown with its scores. Ids are now `<collection>/<file>` (`joplin/entertainer.krn`), so the same file
name in two collections is two scores, and only listed ids are served as before. `Site::open` reads every score once at startup
for its title and composer (486 scores take about 1.4 s in a release build); a file that does not import is listed under the
composer "Unknown", and loading it shows why. `ScoreListing` gained `composer` and `corpus`, and `wire.ts` was regenerated. In
the page the composer drop-down fills the piece drop-down, with previous and next buttons that stay within one composer
(`score_picker/grouping.ts` is pure and tested). The route and argument tests cover two collections, duplicate labels and
naming.

**More corpora (2026-11-25).** The library for the piano roll grew by two more of Sapp's kern editions, both CC BY-NC-SA 4.0
(`LICENSE.txt` of each repository read on that date; his Beethoven sonatas have none and are not used): `mozart-piano-sonatas`
(commit `0f1f49d`, 69 movements) and `joplin` (commit `ad0840e`, 47 rags). They are a harsher test than the chorales (two
staves, chords, sub-spines). `mt-cli check` first passed 31 of 69 and 6 of 47. Fixes, each with a regression test in
`crates/mt-io/tests/kern_fixtures.rs` or the token tests:

- **A rest may carry a staff position** (`8re`, `4rGG`, `4r-`). It was an error; the pitch is now dropped.
- **Ties** moved into their own module, `kern/to_score/ties.rs`. A tie from a sub-spine into the chord after a join (`[8G`,
  then `16c]LL G]`) is routed back to the voice that holds the tied note, so it sustains as written. A tie that opens on a
  grace note leaves the next note untied. A tie between two staves, a tie end with nothing to end (both alternative endings
  close one tie) and a tie never closed are now *warnings*, and the note is read as untied; before they rejected the file. Two
  notes of one chord that continue the same voice's ties are one event.
- **Policy change:** `KernErrorKind::TieEndWithoutStart` and `TieNeverClosed` are gone, and the two assertions of
  `errors_name_the_line_and_field` that expected them became warning tests. Reason: in real editions these are legitimate
  notation (alternative endings, cross-staff ties), not malformed files.
- `mt-cli check` now groups errors by kind (position and pitch removed from the message), so a corpus gives a short list.
- After: **Bach 370 of 370, Mozart 65 of 69, Joplin 42 of 47.** Still failing (each a separate, larger gap, not fixed here):
  - a chord whose notes have different durations (`2dd: 4f#:/ 4a:/`, `8A- 4e-`; 4 files): the IR gives one duration per event,
    so these need splitting into voices;
  - a barline inside an untied note (sonata15-3);
  - an unfolded score with a short measure unit that is not next to a section barline (palmleaf, reflection);
  - a section label used twice (pleasant);
  - a tie with no partner in the adjacent event after routing (roseleaf).
- Cross-staff ties are re-struck, not sustained. Fixing it means ties across voices in the IR.

---

## Decisions

- **MusicXML stays in Phase 0.** The exit criterion only needs `**kern`, but the kern-vs-MusicXML equivalence test (0.8) is a
  cheap, objective oracle for the IR. If Phase 0 drags, 0.8 is the step to move to Phase 1.
- **The server is a real HTTP server, not a static export.** That matches the planned architecture, so nothing in 0.11 gets
  thrown away later. It was planned on `axum`; see "Dependency policy" below. It is local only: it binds `127.0.0.1` and checks
  `Host` (0.11).
- **Minimal external libraries, with the music and audio core always written in-house** (docs/dependencies.md). Dependencies
  approved on 2026-11-25: math libraries (`libm`, `rustfft`), `zip`, `libfuzzer-sys`, `serde`, `serde_json`, `ts-rs`, an HTTP
  server crate and the TypeScript toolchain.
- **The most appropriate language for each job, with Rust as the default** (docs/principles.md). Both rules were set by the
  project owner after 0.1 was first committed.
- **Committed fixtures are our own encodings**, of original music or of public-domain printed editions. The Bach chorale
  encodings (`craigsapp/bach-370-chorales`, also on KernScores) are **CC BY-NC-SA 4.0**. They are not committed: they go in
  `data/` only, and no fixture is transcribed from them.
- **Whatever the server shows carries its attribution** (0.11, docs/data.md).
- **The IR stores written pitch plus a per-staff transposition.** Sounding pitch is derived, and spelled (0.4).
- **Measure units and bar numbers are separate.** A bar split by a repeat sign is two units with one number (0.3).
- **Wavetables respect the table's own Nyquist limit** as well as the output's (0.9).
- **Voices belong to parts, and staff is per event** (0.4). This allows cross-staff voices.
- **`Score` can only be made through a validating builder** (0.4).
- **Key designations in sources are editorial annotations, not ground truth** (0.4).
- **Measure index and notated number are separate**, following DCML's `mc`/`mn` (0.3).
- **The synth is keyed by note keys, not MIDI numbers**, so unisons between voices survive (0.9).
- **The playback adapter lives in the `mt-server` library and `mt-cli` depends on it** (0.9).
- **There's a new crate, `mt-synth-wasm`, with a raw C ABI and no `wasm-bindgen`.** The layering table in docs/workspace.md is
  updated in 0.10.
- **All automation is in `xtask`** (0.1, 0.10, 0.11), so nothing depends on a shell.

## Dependency policy: what it changes in later steps

docs/dependencies.md makes writing it ourselves the default, with two tiers. The music and audio core (including MIDI, MusicXML
and `**kern` parsing, WAV and the synth) uses no third-party crates except numerical math libraries. Approved by the owner on
2026-11-25: math libraries (`libm` and `rustfft` in 0.9), the `zip` crate (0.8), `libfuzzer-sys` (0.6, 0.7, 0.8), `serde`,
`serde_json` and `ts-rs` (0.11), `axum` on `tokio` as the HTTP server (chosen by the owner at 0.11), and the TypeScript
toolchain in `web/` (0.12). `fast-check` is not approved. This table records what the original plan named, and what each step
does now. No decisions remain open.

| Step | The original plan named | Now |
|---|---|---|
| 0.2 | `proptest` | A small property-test harness (seeded generator, shrinking, committed regression files) in its own dependency-free crate, plus our ChaCha8 generator tested against published test vectors. The first step that needs it creates it, and adds it to docs/workspace.md and to the `deny.toml` ledger. |
| 0.3 | `num-rational` | Still ours: a checked rational type in `mt-core`, with no panics on overflow. `num-rational` panics on overflow, and the score IR needs checked arithmetic. The owner may reverse this, since a math library is now allowed. |
| 0.6 | `cargo fuzz` (libFuzzer) | Approved: `libfuzzer-sys`, in `fuzz/` only. The never-panic property tests still carry the guarantee on every platform. |
| 0.7 | none named | Hand-written standard MIDI file reader and writer (music format: always ours). A fuzz target is added. |
| 0.8 | `quick-xml`, `zip` | A hand-written XML reader. Approved: the `zip` crate for the `.mxl` container only, with our limits around it. A fuzz target is added. |
| 0.9 | `libm`, `hound`, `rustfft` | Approved: `libm` (`sin`) and `rustfft` (test-only FFT), as math libraries. Still ours: the WAV writer, because WAV is an audio file format. |
| 0.11 | `axum`, `tower-http`, serde, `ts-rs` | `axum` + `tokio` (owner's choice), `serde`, `serde_json` and `ts-rs` for the wire DTOs. Not used: `tower-http` (static files are our own listing). Still ours: the route handler. |
| 0.12 | Vite, TypeScript, ESLint, Prettier, Vitest, `fast-check` | Approved: all of them except `fast-check`, in `web/` only. |
| Phase 4 | `rmcp` (META-PLAN) | An MCP implementation of our own. META-PLAN.md no longer names crates. |

## Risks

- **Only Windows x86-64 is available locally.** macOS, Linux and ARM aren't verified until there's CI with an OS matrix.
  Setting that up needs a remote, and pushing needs the user's go-ahead (docs/git-workflow.md). Until then, the cross-platform
  rules in docs/cross-platform.md are the safeguard.
- **`cargo fuzz` needs nightly, and libFuzzer support on Windows is limited.** The never-panic property tests run on stable in
  `cargo test`, so the guarantee doesn't depend on fuzzing. Fuzzing runs under WSL, and is not part of `cargo xtask check`.
- **Rational overflow on hostile input.** Mitigated by bounding denominators and using checked arithmetic (0.3, 0.6).
- **Toolchain upgrades bring new lints.** The pin (0.1) makes an upgrade a deliberate commit, not a surprise. Upgrade every few
  releases, so that fixing the new lints stays a small job each time.
- **Hand-written parsers of untrusted formats** (XML, SMF, `**kern`) are the security surface, and so are the limits we wrap
  around the ZIP and HTTP crates. Each has never-panic property tests and explicit size limits (docs/data.md).
- **Maximal clippy (`nursery`, `arithmetic_side_effects`) may be noisy.** Each suppression is a local `#[expect(…, reason)]`.
  If one lint costs more than it catches, disable it in `Cargo.toml` with a recorded reason. Don't let suppressions pile up.
- **Scope.** Phase 0 is five subprojects. If it drags, the order to defer is: 0.8 first, then `fermata_stretch`, then the morph
  LFO.

## Out of scope for Phase 0

- Corpus manifests, per-file licenses and fetching (Phase 1). Until then `ATTRIBUTION.txt` stands in (0.11).
- Kern transposition records (`*ITr`, `*Tr`). They are `Unsupported` (0.6).
- MusicXML export.
- Unfolding MusicXML repeats.
- Spelling for MIDI import (Phase 2's L0 model).
- Analysis overlays.
- WebSocket streaming and the MCP server.
- Dynamics and expressive timing.
- CI.
