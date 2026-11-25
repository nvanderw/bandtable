# Phase 0 plan: workspace, IR, importers, synth port, piano roll

> **Parent:** [META-PLAN.md §8, Phase 0](../META-PLAN.md#8-roadmap-each-phase-ends-on-a-measurable-exit-criterion) · **Index:** [plans/README.md](README.md)
> **Status:** In progress (next: step 0.2) · **Last updated:** 2026-11-24

**Exit criterion:** any Bach chorale loads, displays and plays.

**How to work through this plan**

- Each step is one commit on `main`, made after `cargo xtask check` passes ([AGENTS.md §10](../AGENTS.md#10-before-you-say-youre-done)).
- That commit ticks the step's boxes and updates the status line above and [plans/README.md](README.md) ([AGENTS.md §9](../AGENTS.md#9-git-workflow)).
- If a step grows too big for its section, split it into a subplan under `plans/phase-0/`.

Type and module names are proposals. Change them freely, but keep the invariants, and update this plan when you do.

## Steps

The "Acceptance" list in each step's section must be fully ticked before that step's box is ticked here.

- [x] [0.1 Workspace skeleton, lint config and `xtask`](#01-workspace-skeleton)
- [ ] [0.2 Pitch and interval](#02-pitch-and-interval)
- [ ] [0.3 Time and meter](#03-time-and-meter)
- [ ] [0.4 Score IR](#04-score-ir)
- [ ] [0.5 Tempo map and piano roll](#05-tempo-map-and-piano-roll)
- [ ] [0.6 `**kern` parser](#06-kern-parser)
- [ ] [0.7 MIDI export and import](#07-midi)
- [ ] [0.8 MusicXML import](#08-musicxml-import)
- [ ] [0.9 Synth port and `mt-cli render`](#09-synth-port)
- [ ] [0.10 WASM build](#010-wasm-build)
- [ ] [0.11 Server](#011-server)
- [ ] [0.12 Web shell](#012-web-shell)
- [ ] [0.13 Exit check over all chorales](#013-exit-check)

```
0.1 → 0.2 → 0.3 → 0.4 → 0.5 → 0.6 → 0.7 → 0.8 ─┐
  └──────────────→ 0.9 → 0.10 ──────────────────┼→ 0.11 → 0.12 → 0.13
```

The synth track (0.9–0.10) depends only on 0.1, so it can be done in parallel with the IR and importer track.

## Module layout (by feature)

Each directory is a feature module with a `mod.rs` ([AGENTS.md §3](../AGENTS.md#3-code-organization-style-linting-and-testing)). This is the target layout at the end of Phase 0. Each step creates its part.

```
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

**Workspace**

- The root `Cargo.toml` has:
  - `[workspace]` with `members = ["crates/*", "xtask"]` and `exclude = ["fuzz"]`;
  - `[workspace.package]` with `edition = "2024"` and the license;
  - `[workspace.dependencies]`, empty: there are no third-party crates unless the project owner approves one (AGENTS.md §12).
- `rust-toolchain.toml`: `channel = "stable"`, components `rustfmt` and `clippy`, target `wasm32-unknown-unknown`.
- `.cargo/config.toml` sets `[alias] xtask = "run --package xtask --"`.
- Crates created now: `mt-core`, `mt-io`, `mt-synth`, `mt-cli` (bin, hand-written argument parsing), `mt-server` (lib + bin) and `xtask`.
  - Each starts with a module doc comment stating its responsibility and the crates it may depend on (AGENTS.md §1).
  - Phase 1+ crates are not created yet.

**Lint and format configuration** ([AGENTS.md §3, Linting](../AGENTS.md#linting))

- `[workspace.lints]` holds the full rustc and clippy list. Every crate has `[lints] workspace = true`.
- `clippy.toml`: the `allow-unwrap-in-tests`, `allow-expect-in-tests`, `allow-panic-in-tests` and `allow-indexing-slicing-in-tests` settings, plus the readability thresholds (`too-many-lines-threshold`, `too-many-arguments-threshold`, `excessive-nesting-threshold`).
- `rustfmt.toml`: `newline_style = "Unix"`, `style_edition = "2024"`.
- `deny.toml`: advisories, an allow-list of licenses, and a ban on duplicate versions (with recorded exceptions).
- Lint names change between toolchains. Check each configured lint against the installed clippy (`cargo clippy -- -W help`) so a misspelled lint isn't silently ignored. Denying `unknown_lints` catches typos in `#![deny(...)]` attributes, but **not** in `[workspace.lints]`: see "Departures" below.

**`xtask`** (Rust only; no shell)

- `cargo xtask check` runs these in order and stops at the first failure:
  1. `fmt --check`
  2. `clippy -D warnings`
  3. `test`
  4. `deny check`
  5. the WASM build, once 0.10 lands
  6. the web checks, once 0.12 lands
- If a required tool (`cargo-deny`, the WASM target, `npm`) is missing, it prints the exact install command instead of failing obscurely.
- It runs child processes with `std::process::Command` and works with `std::path`. It never assumes a particular shell.

**Repository files:** check `.gitignore` and `.gitattributes` against the new files (the `Cargo.lock`, `target/` and `fuzz/` entries).

**Acceptance**

- [x] `cargo xtask check` passes on the empty workspace.
- [x] `mt-cli --help` and `mt-server --help` run.
- [x] A deliberately bad line (for example an `unwrap()` in library code) fails `cargo xtask check`. Try it, then remove it.
- [x] `unknown_lints` is denied, and every configured lint exists in the installed toolchain. A misspelled lint in `[workspace.lints]` fails `cargo xtask check` (see "Departures" below).

**Departures from the plan, found while implementing 0.1**

- **`unknown_lints = "deny"` does not catch a typo in `[workspace.lints]`.** Cargo passes those as command-line flags, and rustc reports an unknown command-line lint as a plain warning that neither `-D warnings` nor `-D unknown-lints` escalates. The `clippy` step in `xtask` therefore fails when clippy's output contains that warning. In-source `#![deny(clippy::typo)]` is a hard error.
- **`clippy::redundant_pub_crate` is allowed workspace-wide.** It demands `pub` in private modules, which contradicts both `unreachable_pub` (denied) and the `pub(crate)`-by-default rule. The reason is recorded in `Cargo.toml`.
- **`clippy::multiple_crate_versions` is allowed workspace-wide**, because `cargo deny` bans duplicates and records exceptions in `deny.toml`.
- **The `no_std` lints are denied in `mt-synth/src/lib.rs`, not in the workspace table**, because they would flag every `std` crate.
- **`unsafe_code = "forbid"` cannot be overridden locally.** Step 0.10's `mt-synth-wasm` will therefore have to opt out of `[lints] workspace = true` and carry its own lint table.
- **No license is set.** None has been chosen, so `[workspace.package]` has `publish = false` and `deny.toml` ignores private crates. Revisit when a license is chosen.
- **`mt-io` has no dependency on `mt-core` yet.** The new `unused_dependencies` cargo lint warns on an unused dependency. Add it with the first use.
- **`mt-cli`, `mt-server` and `xtask` parse their arguments by hand, and `xtask` has no error crate.** The project owner made "minimal external libraries, invent it ourselves" a hard rule after 0.1 was first committed (AGENTS.md §12), so `clap` and `anyhow` were removed. Only `--help` and `--version` exist; `--scores` and `--port` arrive with 0.11.
- **`deny.toml` is the dependency ledger.** `[bans] allow` lists our own crates, so any other crate fails `cargo deny check`. Tested with a throwaway dependency. A new workspace crate must be added to that list when it is created.
- `clippy.toml` also sets `doc-valid-idents` for proper names such as MusicXML.
- `rust-toolchain.toml` makes rustup update `stable` and install the wasm target on first use.
- On Windows, building needs the Windows SDK, and Smart App Control blocks freshly built executables. Verification here ran under WSL2 (Ubuntu), with `CARGO_TARGET_DIR` on the Linux filesystem.

## 0.2 Pitch and interval

Modules: `mt-core/src/pitch/` (`letter`, `tpc`, `spelled`, `midi`) and `mt-core/src/interval/` (`interval`, `quality`).

**Types**

- `Letter` (C…B).
- `Tpc(i32)`, a position on the line of fifths with F = −1, C = 0, G = 1, … The formula is `tpc = base(letter) + 7·alter`. It gives the letter and the alteration back exactly.
- `Octave(i8)` in scientific pitch notation. The octave goes with the *letter*, so B♯3 and C4 are different pitches with the same MIDI number (60), and C♭4 is MIDI 59.
- `SpelledPitch { tpc, octave }`, with private fields and checked constructors.
- `Interval { steps: i32, semitones: i32 }`: diatonic steps (unison = 0, third = 2) and semitones.
- `MidiNote(u8)`, range 0–127.

**Algebra**

- `Interval` is the group ℤ²: `Add`, `Sub`, `Neg` and `ZERO`. Arithmetic is checked, per AGENTS.md §3.
- Pitches form an affine space over it: `SpelledPitch − SpelledPitch → Interval`, and `SpelledPitch + Interval → Option<SpelledPitch>`. Internally a pitch maps to ℤ² coordinates measured from C0.
- `Interval::fifths() = 7·semitones − 12·steps` is the homomorphism onto the line of fifths (P5 ↦ 1, M2 ↦ 2, A1 ↦ 7, P8 ↦ 0).
- `Interval` also has `quality()` (P/M/m/A^n/d^n), `simple()` (compound reduction, using `rem_euclid`) and `inverted()`.
- `Display` uses ♯/♭/𝄪/𝄫. `FromStr` accepts ASCII (`C#4`, `Bb3`, `Fx5`, `M3`, `d7`).
- `SpelledPitch::to_midi() → Result<MidiNote, _>` is the lossy projection. **There is no inverse.**

**Acceptance**

- [ ] The `proptest` strategies for `Tpc`, `SpelledPitch` and `Interval` live next to their types, behind the `proptest` feature.
- [ ] Proptest: associativity, identity, inverses and commutativity of `Interval`.
- [ ] Proptest: `tpc(p + i) = tpc(p) + i.fifths()`; `midi(p + i) = midi(p) + i.semitones` when in range; `(p + i) − p = i`.
- [ ] Proptest: `simple()` is idempotent; `i.simple() + i.inverted() = P8` for simple, non-unison intervals; `FromStr ∘ Display` is the identity.
- [ ] Known values: F♯4 − C4 = A4; G♭4 − C4 = d5; C5 − B♯4 = d2; C♯4 ≠ D♭4 although their MIDI numbers are equal.

## 0.3 Time and meter

Modules: `mt-core/src/time/` and `mt-core/src/meter/` (`time_signature`, `hierarchy`, `measure`).

**Time types**

- `Time(Ratio<i64>)` is a position in whole notes, where 0 is the start of the first notated event (the start of the pickup, if there is one).
- `Duration(Ratio<i64>)` is ≥ 0, enforced by its constructor.
- `Time + Duration → Time`, and `Time::duration_since(Time) → Option<Duration>`.
- `num-rational` panics on overflow, so the public operations are checked. Importers also bound denominators (reject anything over 2²⁰).

**Meter**

- `TimeSignature { numerator, denominator }` is the notated signature. A denominator that isn't a power of two is a typed `Unsupported` error for now.
- `Meter` is the hierarchy: `levels: Vec<Duration>` from the measure down to the 16th, each level dividing the one above it.
  - Simple meters split the beat in two.
  - Compound meters (numerator 6, 9 or 12) have a dotted beat: in 6/8 the levels are 3/4 → 3/8 → 1/8 → 1/16.
- `Meter::weight(offset_in_measure) → u8` is the number of grid levels that contain the offset. This is the metric grid of Lerdahl & Jackendoff (*GTTM*, 1983), which Temperley's meter model also uses.

**Measures**

- `Measure` has:
  - `index: MeasureIndex`, a 0-based count of every measure.
  - `number: Option<MeasureNumber>`, the notated number. This follows DCML's `mc` vs `mn` distinction.
  - `start: Time`, `nominal: Duration`, `actual: Duration`.
  - `barline: Barline` (regular, double, final, repeat-start, repeat-end, repeat-both).
- A pickup has no notated number and gets number 0, as MusicXML's `implicit="yes"` and music21 do.
- **Incomplete measures are not only first and last.** In `chor001.krn`, bar 7 (2 beats in 3/4) ends at a repeat sign and complements the 1-beat pickup. Validation therefore accepts `actual < nominal` at the start, at the end, and next to repeat or section barlines. Anywhere else it's a violation. `actual > nominal` is always a violation.

**Acceptance**

- [ ] Proptest: a tuplet of n notes of value d/n sums to exactly d, for any n and d; `Time` and `Duration` arithmetic never panics (it returns `None` on overflow).
- [ ] Metric weights for 2/2, 3/4, 4/4, 6/8 and 9/8 match hand-computed grids.
- [ ] Proptest: every level of a generated `Meter` divides the level above it.
- [ ] Validation tests for a pickup, a short bar before a repeat sign, a short bar in the middle (a violation) and an overfull bar (a violation).

## 0.4 Score IR

Modules: `mt-core/src/key/` (`key_signature`, `mode`) and `mt-core/src/score/` (`part`, `event`, `builder`, `validation`, `sounding`, `expansion`).

**Structure**

`Score` contains:

- `metadata`: title, composer, catalog number such as BWV, and the raw reference records.
- `measures`, a single global timeline of measures.
- `meter_changes`.
- `parts: Vec<Part>`.
- `key_annotations`.
- `expansions`.

`Part { name, abbreviation, staves: Vec<Staff>, voices: Vec<Voice> }`.

- **Voices belong to parts, not staves.** Each event carries its `StaffId`, so a voice that crosses staves (piano music) is representable. This keeps voices, staves and parts as three separate things (AGENTS.md §2).
- `Staff` holds its clef and key-signature timelines. Key signatures are per staff, because transposing instruments differ.

**Events**

- An `Event` has `id`, `onset`, `duration`, `staff`, `fermata: bool`, `grace: bool` and a `kind`.
- `kind` is either `Notes(Vec<Note>)` (a chord is one event) or `Rest { visible }`.
- A `Note` has `id: NoteId`, `pitch: SpelledPitch` and `tie: { from_prev, to_next }`.
- Fermatas are kept from the start, because they mark the chorales' phrase endings and Phase 2's cadence models will need them.

**Keys**

- `KeySignature(i8)` is a count of fifths. Non-standard signatures (`*k[b-e-f#]`) are `Unsupported` for now.
- `Key { tonic: Tpc, mode: Mode }`. `Mode` covers major, minor and the church modes (some chorales are modal).
- A key designation in the source (kern `*G:`) is stored as `KeyAnnotation { at, key, source: Editorial }`. **It is the encoder's opinion, never ground truth for evaluation.**

**Repeats**

- Kern expansion lists (`*>[A,A,B]`, `*>norep[A,B]`) and section labels are recorded as `Expansion { name, sections }`.
- `unfold(&Score, &Expansion) → Result<Score>` produces the played order.
- MusicXML repeat barlines are recorded but not unfolded in Phase 0.

**Construction**

- `ScoreBuilder` is the only way to make a `Score`. `build()` returns `Result<Score, Vec<Violation>>` and checks that:
  - events within a voice are sorted and don't overlap;
  - voices fill their measures, or the gaps are covered by rests;
  - notes crossing a barline are tied;
  - ties match;
  - measures pass the 0.3 rules.
- `Score`'s fields are private. This is parse, don't validate: once a `Score` exists, it is valid.

**Sounding view**

- `sounding_notes(&Score) → Result<Vec<SoundingNote>, TieError>` merges tie chains into one sounding note. Each sounding note keeps `notes: Vec<NoteId>` back to its notated notes, plus part, voice and fermata.
- A tie must join notes with the same *spelled* pitch in the same voice. A tie between enharmonics or across voices is a typed error with the measure and voice. Step 0.13 shows whether real data needs anything more lenient.
- Grace notes stay in the notated view, but in Phase 0 they're left out of the sounding view and of the measure sums.

**Acceptance**

- [ ] A `proptest` strategy generates valid scores, via the builder, for use by later steps.
- [ ] Proptest: every score the builder accepts passes `validate()`. Sounding notes preserve total sounding duration per voice and never overlap within a voice.
- [ ] Tie chains across barlines, chords with some notes tied, and an enharmonic tie (an error) are tested.
- [ ] Every `Violation` variant has a test that triggers it.
- [ ] A unison between two voices stays two sounding notes.
- [ ] `unfold` with `[A,A,B]` repeats section A's events with shifted onsets.

## 0.5 Tempo map and piano roll

Module: `mt-core/src/performance/` (`seconds`, `tempo_map`, `options`, `piano_roll`).

**Tempo map**

- `Seconds(f64)` is finite and ≥ 0. This is the first place floating point appears, and only on the performance side.
- `TempoMap { segments: Vec<(Time, QuarterBpm)> }` is piecewise constant.
- `seconds_at(Time) → Seconds` integrates exactly in rationals and converts to `f64` once at the end. The conversion is monotone and one way only.

**Performance options**

- `PerformanceOptions { default_bpm: 80, fermata_stretch: 1.0, velocity: 80, expansion: Option<name> }`.
- A fermata stretch is implemented as a local tempo segment over the fermata's span. That way the tempo map is the only route from score time to seconds.

**Piano roll**

- `PianoRoll` has `notes`, `measures` (start in seconds and number), `voices` (id, part name), and `duration`.
- A `RollNote` has `midi`, `start`, `end`, `velocity`, `part`, `voice` and `source`.
  - `source` is `Notated(Vec<NoteId>)` when the note comes from a score, or `Performance` when it comes from MIDI import.
  - Notes are keyed by `source`, so later overlays can link back to the score.

**Acceptance**

- [ ] Proptest: `seconds_at` increases strictly with time, for any tempo map with positive tempos.
- [ ] Proptest: the piano roll has one note per sounding note, with `start < end`.
- [ ] A tempo change mid-piece, and a fermata stretch that shifts later onsets, give hand-computed seconds.
- [ ] A unison between two voices gives two roll notes.

## 0.6 `**kern` parser

Module: `mt-io/src/kern/`, split by feature: `record` (record types), `spine` (spine paths), `token` (kern tokens), `interpretation`, `to_score` (mapping onto the IR) and `error`.

**`record` and `spine`: the Humdrum spine engine**

- Input is `&str`. Both `\n` and `\r\n` are accepted, because downloaded corpora may have either.
- Record types: `!!!KEY: value` reference records, `!!` global and `!` local comments, `*` interpretations, `=` barlines, and data.
- Tab-separated fields, with spine-path tracking through `*^` (split), `*v` (join adjacent), `*x` (exchange), `*+` (add) and `*-` (terminate). `.` is a null token.
- Non-`**kern` spines (`**dynam`, `**text`, `**fb`, `**harm`) are tracked for structure and their content ignored. `**harm` and `**fb` will matter in Phase 2.

**`token`: kern tokens**

- **Durations:** reciprocal values with dots (`4`, `4.`, `8..`), `0` (breve) and `00` (long), and rationals (`3%2` = 2/3 of a whole note).
- **Pitch:** `c` = C4, `cc` = C5, `C` = C3, `CC` = C2. Accidentals are `#`, `##`, `-`, `--`; `n` is an explicit natural.
- **Other tokens:**
  - `r` is a rest.
  - Ties are `[`, `_` and `]`.
  - `;` is a fermata.
  - `q` and `Q` are grace notes.
  - Space-separated subtokens form a chord.
- Beams, slurs, phrase marks, stems, articulations and editorial marks are accepted and ignored. `y` (invisible) makes a rest invisible.

**`interpretation`**

- Interpretations handled: `*M3/4`, `*k[f#]`, `*G:` / `*g:` / `*d:dor`, `*MM100`, `*clef…`, `*I"Name`, `*I'abbr`, `*Ivox`, `*staffN`, `*partN`, `*>[…]`, `*>norep[…]`, `*>Label`.
- Barlines: `=`, `=N`, `==`, `=:|!`, `=!|:`, `=:|!|:`.
- Unknown interpretations go into `ParseReport.warnings`. They are not errors.

**`to_score`: mapping spines to the IR**

- Each initial `**kern` spine is a staff. `*partN` / `*staffN` group staves into parts; without them, each spine is its own part.
- **Kern lists spines from the bottom staff up** (`chor001.krn` goes bass, tenor, alto, soprano). The parts are reversed into top-down score order.
- Sub-spines created by `*^` become additional voices of that staff's part, numbered left to right (layer 1 = leftmost, as Verovio does).
- Notes before the first numbered barline form the pickup, if they're shorter than a full measure.

**`error`**

- `KernError { line, field, kind }` with messages like `line 42, field 3: tie end "]" on C♯4 has no open tie in this voice`.
- The parser is total: every loop advances through the input, and all rational arithmetic is checked (0.3).

**Fixtures**

- In `tests/fixtures/kern/`, written by us, CC0, and listed in `tests/fixtures/LICENSES.md`:
  - `pickup_repeat.krn`: anacrusis, an incomplete bar at a repeat sign, expansion labels.
  - `spine_split.krn`
  - `ties_chords.krn`
  - `tuplets.krn` (`12`, `3%2`)
  - `accidentals.krn` (double accidentals, B♯/C♭ across octaves)
  - `fermatas_grace.krn`

**Acceptance**

- [ ] Each submodule has unit tests for its own grammar: the spine engine on spine-only inputs, the token parser on tokens alone.
- [ ] Proptest: the token parser round-trips with a token printer (`parse ∘ print = id`) on generated tokens.
- [ ] Proptest: a generated `Score` (from 0.4's strategy), printed as kern by a test-only writer and parsed again, gives back the same score.
- [ ] Each fixture has a test asserting its full expected IR.
- [ ] Proptest: the parser never panics on arbitrary input, or on fixtures with lines mutated, and terminates within a time bound.
- [ ] A CRLF copy of each fixture parses to the same IR as the LF original.
- [ ] `fuzz/fuzz_targets/kern_parse.rs` builds (`cargo +nightly fuzz build`), with the fixtures as its seed corpus.

## 0.7 MIDI

Module: `mt-io/src/midi/` (`export`, `import`).

**Export: `Score → SMF`**

- Uses PPQ 960 (= 2⁶·3·5). Ticks come straight from rational time.
- An onset that can't be represented at that resolution (a septuplet, for example) is rounded, and the rounding is reported, not hidden.
- Format 1: track 0 holds tempo, time-signature and key-signature meta events; one track and one channel per part, with the part name as the track name.
- The SMF key-signature meta event needs a major/minor flag. It comes from an editorial key annotation if there is one, and is otherwise major. That makes the export lossy, and the loss is documented.

**Import: `SMF → PianoRoll` only**

- Pairs note-ons with note-offs first-in-first-out for the same pitch, and treats a note-on with velocity 0 as a note-off.
- Reads tempo changes, and supports formats 0 and 1. SMPTE time division is `Unsupported`.
- Note-ons that are never closed are ended at the end of the track, with a warning.
- Voices are (track, channel) pairs.
- **There is no spelling.** The MIDI → spelled direction is the job of Phase 2's L0 model.

**Acceptance**

- [ ] Proptest: for generated scores, `Score → SMF → PianoRoll` matches `Score → PianoRoll` (same pitches and order, onsets within one tick).
- [ ] Proptest: import never panics on arbitrary bytes.
- [ ] Unit tests: running status, a velocity-0 note-off, overlapping notes on the same pitch, a note-on that is never closed.
- [ ] A fuzz target for import builds.

## 0.8 MusicXML import

Module: `mt-io/src/musicxml/` (`archive` for `.mxl`, `reader` for streaming XML, `to_score`).

**Inputs**

- `score-partwise` only. `score-timewise` is `Unsupported`.
- `.musicxml` / `.xml`, and `.mxl` (zip, via `META-INF/container.xml`) using the `zip` crate.
- Parsed with streaming `quick-xml`.

**Elements handled**

- From `part-list`: part names.
- `measure`: `number`, and `implicit="yes"` for a pickup.
- `attributes`:
  - `divisions`;
  - `key` (`fifths`, `mode`);
  - `time` (`senza-misura` is `Unsupported`);
  - `clef` and `staves`.
- `note`:
  - `pitch` (`step`, `alter`, `octave`). A fractional `alter` is `Unsupported`.
  - `rest`, `chord`, `voice` and `staff`.
  - `duration`, which becomes the rational `duration / (4·divisions)`.
  - `tie` (sound), `grace`, and `notations/fermata`.
  - `cue` notes are skipped.
- `backup` and `forward` move the cursor; `barline` repeats; `sound tempo`.

**Voice mapping:** a MusicXML voice number is per part and can cross staves. That maps directly onto 0.4's design (voices in parts, staff on each event).

**Acceptance**

- [ ] Each kern fixture in 0.6 has a hand-written MusicXML twin in `tests/fixtures/musicxml/`. Both import to the same IR after normalization (measures, meter, key signatures, sounding notes; ids ignored).
- [ ] An `.mxl` copy of one fixture imports to the same IR as its `.musicxml` original.
- [ ] Unit tests for the `backup`/`forward` cursor and for a voice that crosses staves.
- [ ] Proptest: import never panics on arbitrary bytes, or on fixtures with elements mutated. A fuzz target builds.

## 0.9 Synth port

Modules: `mt-synth/src/` (`wavetable`, `oscillator`, `envelope`, `voice`, `voice_pool`, `event_queue`, `synth`), plus `mt-server/src/playback/` and `mt-cli/src/render/`.

**Crate setup**

- `mt-synth` is `#![no_std]` + `alloc`, and uses `libm` for `sin`.
- It denies `clippy::indexing_slicing` and `clippy::panic`, and also the `no_std` lints (`std_instead_of_core` and the others; AGENTS.md §3).

**Modules**

| Module | Contents |
|---|---|
| `wavetable` | Harmonic series for sine, triangle, square and saw; band-limited table sets |
| `oscillator` | Phase accumulator, linear interpolation, morphing between shapes (like the TS `getBlendedSample`) |
| `envelope` | Per-sample linear ADSR. Retriggering and release both start from the current level, as the TS version does |
| `voice` | Oscillator + amp envelope + morph envelope with depth + LFO on morph position |
| `voice_pool` | Voice allocation, release and stealing |
| `event_queue` | Fixed-capacity queue of events sorted by frame |
| `synth` | Ties these together: `new`, `schedule`, `render`, mixing |

**Events**

- `SynthEvent { frame: u64, kind }`, where `kind` is `NoteOn { key: NoteKey(u32), freq_hz, velocity }`, `NoteOff { key }` or `AllOff`.
- **Voices are keyed by a caller-chosen `NoteKey`, not by MIDI number.** The TS `VoicePool` keyed by MIDI note, which would merge a unison between two chorale voices into one note.

**Band limiting (fixes the TS behavior)**

- Table k holds the shape's harmonics with harmonic *number* ≤ hₖ. For frequency f, use the largest table with hₖ·f ≤ sr/2. For f ≥ sr/2 the voice is silent.
- The TS version indexed by *count* of harmonics. With odd harmonics only (square, triangle), that let partials through up to about 2× Nyquist, and f > sr/2 gave an index of −1.
- The TS version also kept one table per harmonic count: about 1,200 tables of 1,024 samples per shape for a 20 Hz floor at 48 kHz, roughly 5 MB per shape. That's too much for a worklet.
- The port spaces hₖ in thirds of an octave (about 30 tables per shape), with 2,048-sample tables. The trade-off: in the worst case, the top third-octave of harmonics below Nyquist is missing.

**Real-time contract**

- `Synth::new(config, sample_rate)` does all the allocation: tables, voices, and a fixed-capacity event queue.
- `schedule()` returns `Err(QueueFull)` rather than growing the queue.
- `render(&mut self, out: &mut [f32])` applies events at their exact sample offsets within the block.
- Mixing: the sum of the voices times the master gain, clamped to [−1, 1].
- Voice stealing takes released voices first, then the oldest voice, with a 2 ms fade-out to avoid clicks.

**Adapter and CLI**

- `mt_server::playback::events_for(&PianoRoll) → Vec<PlaybackNote { key, start, end, freq_hz, velocity }>` is defined once, in the `mt-server` library. The server sends this list to the browser (0.11), and `mt-cli` depends on `mt-server`'s library to reuse it. AGENTS.md §1 puts this adapter in `mt-server` or `mt-cli`, and allows `mt-cli` to depend on any crate.
- Frequency is 12-TET from MIDI for now. Because the IR keeps spelled pitch, tunings that depend on spelling (such as meantone) are possible later.
- `mt-cli render <score> -o out.wav [--bpm N] [--expansion NAME]`: import → `PianoRoll` → playback notes → `SynthEvent`s → 32-bit float WAV via `hound`.
- `mt-cli midi <score> -o out.mid`.

**Acceptance**

- [ ] Proptest the band-limit invariant over shape and f ∈ [20, sr/2): the highest harmonic in the chosen table × f ≤ sr/2.
- [ ] Alias spectrum test: render a 5 kHz square at 48 kHz, FFT it (`rustfft` as a dev-dependency), and assert that energy at the alias frequencies is below −80 dB relative to the fundamental.
- [ ] Unit tests for each envelope segment, including a retrigger during release.
- [ ] Model-based proptest of `voice_pool`: random sequences of note-on, note-off and steal agree with a simple reference model (no lost notes, unisons kept, the oldest voice is stolen).
- [ ] Zero allocation: an integration test with a counting `#[global_allocator]` asserts that `schedule` and `render` allocate nothing after `new`.
- [ ] Golden audio: a fixed event list renders to a committed reference (`tests/fixtures/audio/*.f32`, little-endian, under 100 KB) within a tolerance of 1e-5.
  - Regenerate it with `UPDATE_GOLDEN=1`.
  - Any regeneration must be justified in its commit message (AGENTS.md §5).
- [ ] Determinism: the same events and config give bit-identical output on the same platform.
- [ ] `mt-cli render` on a fixture produces a WAV, and its duration matches the piano roll.

## 0.10 WASM build

Crate: `mt-synth-wasm`, plus `xtask/src/wasm/`.

**A new crate, `mt-synth-wasm`**

- A `cdylib` that depends only on `mt-synth`.
- This is the only crate allowed `unsafe`, because it exports a C ABI. Every unsafe block carries a `// SAFETY:` comment (`undocumented_unsafe_blocks`).
- **AGENTS.md §1's layering table is updated in the same commit.** Keeping the FFI out of `mt-synth` keeps that crate free of `unsafe` and independent of any target.

**No `wasm-bindgen`**

- `AudioWorkletGlobalScope` has no `fetch` and, in some browsers, no `TextDecoder`, and `wasm-bindgen`'s generated JS assumes both.
- A raw C ABI with a hand-written loader of about 50 lines is simpler.
- Exports:
  - `synth_new(sample_rate) → handle`
  - `synth_schedule(handle, key, start_s, end_s, freq, vel) → status`
  - `synth_clear(handle)`
  - `synth_render(handle, frames) → *const f32`, which renders into a preallocated 128-frame buffer.
- The wrapper converts seconds to frames.

**Loading**

1. The main thread fetches and compiles the `.wasm`.
2. It passes the `WebAssembly.Module` to the worklet in `processorOptions`. Modules are structured-cloneable.
3. The worklet instantiates it synchronously in its constructor. Table generation happens there, never in `process()`.

**Build**

- `cargo xtask wasm` builds with `--release --target wasm32-unknown-unknown` and `panic = "abort"`, then copies the module into `web/public/` using `std::fs`. There's no npm script and no `cp`.
- Size budget: under 200 KB. Tables are generated at startup, not embedded.

**Acceptance**

- [ ] The wrapper's logic compiles natively, and its seconds-to-frames conversion and status codes have unit tests.
- [ ] `cargo xtask wasm` succeeds, and `cargo xtask check` now includes it.
- [ ] The module size is under budget. `xtask` checks it and fails if it's over.
- [ ] The AGENTS.md §1 table includes `mt-synth-wasm`.

## 0.11 Server

Crate: `mt-server` (`wire`, `playback`, `routes`), plus `xtask/src/codegen/`.

**Command line:** `mt-server --scores <dir> [--port 3000]`.

**Routes**

- `GET /api/scores` lists the `.krn`, `.musicxml` and `.mxl` files as `{ id, title }`, sorted.
- `GET /api/scores/{id}` returns `ScoreView { meta, roll, playback }`.
  - Only ids from the listing are accepted, so there's no path traversal.
  - Parse errors return 422 with the typed error message.
  - Parsing runs in `spawn_blocking`.
- A static fallback serves `web/dist` with `tower-http` `ServeDir`.

**Wire types**

- DTOs in `wire` derive `Serialize` and `ts_rs::TS`, mapping from `mt-core` types. `mt-core` doesn't depend on serde or ts-rs.
- `cargo xtask codegen` writes the TS types to `web/src/generated/` (with LF line endings).
- `cargo xtask check` fails if the files on disk differ from a fresh generation.

**Acceptance**

- [ ] The mapping from `mt-core` types to wire DTOs has unit tests, and DTOs survive a JSON round trip (proptest).
- [ ] Route tests via `tower::ServiceExt::oneshot` against the fixtures directory: listing, a successful view, a 422, and a rejected unknown id (including `../` ids).
- [ ] `cargo xtask codegen` is idempotent, and its staleness check is part of `cargo xtask check`.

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
| `src/generated/` | `ts-rs` output. Never edited by hand |

**Rules**

- **TS has no music logic.** It doesn't convert MIDI to frequency, and the only time conversion it does is seconds to pixels. Everything else comes from the server.
- The playhead is `ctx.currentTime − t0`, drawn on `requestAnimationFrame`, with auto-scroll.
- The worklet is a separate Vite entry, loaded with `new URL('./synth-worklet.ts', import.meta.url)`.
- In dev, Vite proxies `/api` to `localhost:3000`. In production, `mt-server` serves `web/dist`.

**Tooling** ([AGENTS.md §3, Linting](../AGENTS.md#linting))

- The strict `tsconfig.json` flags.
- ESLint flat config (`strictTypeChecked`, `stylisticTypeChecked`), with warnings as errors.
- Prettier with `endOfLine: "lf"`.
- Vitest.
- npm scripts call only Node-based tools. `cargo xtask check` runs `tsc`, ESLint, the Prettier check, Vitest and `vite build` when `web/` exists.

**Acceptance**

- [ ] Vitest: `geometry` round trips (x → seconds → x) and hit testing, with property tests via `fast-check`.
- [ ] `vite build` bundles the worklet and the WASM correctly. Check the built output, not only dev mode.
- [ ] `cargo xtask check` includes the web checks, and they pass.
- [ ] Manual check: load `chor001.krn` and confirm that the four voices are colored, bar 1 starts after a one-beat pickup, the repeat is played according to the expansion, and the audio is in sync with the playhead.

## 0.13 Exit check

Module: `mt-cli/src/check/`.

**`mt-cli check <dir>`** runs, on every score in the directory (in sorted order): parse, build/validate, sounding notes, piano roll, and the MIDI round trip. It prints counts per error kind and exits non-zero if any score fails.

**Corpus test**

- An `#[ignore]`d integration test runs the check over `data/bach-370-chorales/kern/`. If that folder is missing, it skips with a message.
- Expect 370 files; there is no `chor150.krn`.

**Getting the data:** the README explains the manual step, `git clone https://github.com/craigsapp/bach-370-chorales data/bach-370-chorales`, and states its license. Fetch code waits for Phase 1's `mt-corpus`.

**Fixing failures:** fix what the check finds. Each fix gets a fixture of our own that reproduces it. The commit message records the error counts before and after.

**Acceptance**

- [ ] `mt-cli check data/bach-370-chorales/kern` reports 370 of 370 OK, with zero errors.
- [ ] Every bug found has a regression fixture of our own.
- [ ] The README's status and getting-started sections are updated.
- [ ] The exit criterion is met, Phase 0 is ticked in [plans/README.md](README.md), and "Current state" moves to Phase 1.

---

## Decisions

- **MusicXML stays in Phase 0.** The exit criterion only needs `**kern`, but the kern-vs-MusicXML equivalence test (0.8) is a cheap, objective oracle for the IR. If Phase 0 drags, 0.8 is the step to move to Phase 1.
- **The server is a real HTTP server, not a static export.** That matches the planned architecture, so nothing in 0.11 gets thrown away later. It was planned on `axum`; see "Dependency policy" above.
- **Minimal external libraries, written in-house** (AGENTS.md §12), and **the most appropriate language for each job, with Rust as the default** (AGENTS.md §0). Both were set by the project owner after 0.1 was first committed.
- **Committed fixtures are our own encodings.** The Bach chorale encodings (`craigsapp/bach-370-chorales`, also on KernScores) are **CC BY-NC-SA 4.0**. They are not committed: they go in `data/` only.
- **Voices belong to parts, and staff is per event** (0.4). This allows cross-staff voices.
- **`Score` can only be made through a validating builder** (0.4).
- **Key designations in sources are editorial annotations, not ground truth** (0.4).
- **Measure index and notated number are separate**, following DCML's `mc`/`mn` (0.3).
- **The synth is keyed by note keys, not MIDI numbers**, so unisons between voices survive (0.9).
- **The playback adapter lives in the `mt-server` library and `mt-cli` depends on it** (0.9).
- **There's a new crate, `mt-synth-wasm`, with a raw C ABI and no `wasm-bindgen`.** AGENTS.md §1 is updated in 0.10.
- **All automation is in `xtask`** (0.1, 0.10, 0.11), so nothing depends on a shell.

## Dependency policy: what it changes in later steps

AGENTS.md §12 makes writing it ourselves the default, and an approved third-party crate the exception. Where a step below names a crate, the rule wins. Each step starts from the in-house column. A step that really needs the crate asks the project owner first and records the approval (§12); nothing below is approved yet.

| Step | The plan names | In-house instead (default), or a decision for the owner |
|---|---|---|
| 0.2 | `proptest` | A small property-test harness (seeded generator, shrinking, committed regression files) in its own dependency-free crate, plus our ChaCha8 generator tested against published test vectors. The first step that needs it creates it, and adds it to AGENTS.md §1 and to the `deny.toml` ledger. |
| 0.3 | `num-rational` | A checked rational type in `mt-core`, with no panics on overflow. |
| 0.6 | `cargo fuzz` (libFuzzer) | The never-panic property tests cover the guarantee on stable. The fuzz target needs `libfuzzer-sys`: **decision for the owner**, or drop that acceptance item. |
| 0.7 | none named | Hand-written standard MIDI file reader and writer. |
| 0.8 | `quick-xml`, `zip` | A hand-written XML reader. `.mxl` needs ZIP and Inflate: write them, or **decision for the owner**, or defer `.mxl`. |
| 0.9 | `libm`, `hound`, `rustfft` | Our own `sin`, WAV writer and a small test FFT. |
| 0.11 | `axum`, `tower-http`, serde, `ts-rs` | An HTTP/1.1 server over `std::net`, JSON writing and parsing, and TS type generation in `xtask`. This is the largest piece: **decision for the owner** on scope. |
| 0.12 | Vite, TypeScript, ESLint, Prettier, Vitest, `fast-check` | npm packages count too. **Decision for the owner** on which build tools are acceptable. |
| Phase 4 | `rmcp` (META-PLAN) | An MCP implementation of our own. META-PLAN.md still names `num-rational`, `quick-xml`, `midly`, `hound`, `axum` and `rmcp`, and is not edited here; those mentions are superseded by AGENTS.md §12. |

## Risks

- **Only Windows x86-64 is available locally.** macOS, Linux and ARM aren't verified until there's CI with an OS matrix. Setting that up needs a remote, and pushing needs the user's go-ahead (AGENTS.md §9). Until then, the cross-platform rules in AGENTS.md §3 are the safeguard.
- **`cargo fuzz` needs nightly, and libFuzzer support on Windows is limited.** The never-panic proptests run on stable in `cargo test`, so the guarantee doesn't depend on fuzzing. Fuzzing can run under WSL.
- **`Ratio<i64>` overflow on hostile input.** Mitigated by bounding denominators and using checked arithmetic (0.3, 0.6).
- **Maximal clippy (`nursery`, `arithmetic_side_effects`) may be noisy.** Each suppression is a local `#[expect(…, reason)]`. If one lint costs more than it catches, disable it in `Cargo.toml` with a recorded reason. Don't let suppressions pile up.
- **Scope.** Phase 0 is five subprojects. If it drags, the order to defer is: 0.8 first, then `fermata_stretch`, then the morph LFO.

## Out of scope for Phase 0

- Corpus manifests and fetching (Phase 1).
- MusicXML export.
- Unfolding MusicXML repeats.
- Spelling for MIDI import (Phase 2's L0 model).
- Analysis overlays.
- WebSocket streaming and the MCP server.
- Dynamics and expressive timing.
- CI.
