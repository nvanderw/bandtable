# Plans

This is the index of every implementation plan, and the one place that records where the project stands.

## Current state

| | |
|---|---|
| **Status** | The synth, its WASM module, its Web Audio code and the property-test harness moved here from the music-synthesis repository on 2026-12-15, with their history ([its synth split plan](https://github.com/nvanderw/music-synthesis/blob/main/plans/synth-split.md), steps X.5 and X.6). The crates are `bandtable`, `bandtable-wasm` and `bandtable-proptest`; `cargo xtask check` holds the workspace. The npm package `bandtable` and the first release, 0.1.0, are that plan's X.7 (2026-12-16): `cargo xtask release` tags `v0.1.0` for the crates and `web-v0.1.0` for the built package, and an empty npm project and an empty Cargo project were shown to take them by git ([docs/workspace.md](../docs/workspace.md), "Releases"). |
| **Known failures** | 2, both owned by [soak-findings.md](soak-findings.md) (F.1 and F.2) |
| **Last updated** | 2026-12-16 |

## Plans

- [ ] **Property search**: labels, a simulator of the synth's control surface, libFuzzer over choice sequences,
      block-length independence as a law of the synth, and `cargo-mutants` → [property-search.md](property-search.md) (G.0
      to G.4, G.8 and G.9 done; G.5, G.10, G.6, G.7 and G.11 open)
- [ ] **Soak findings**: the failures `cargo xtask soak` finds, each recorded as a known failure and fixed in a step of its
      own: a stuck note after preset choices, the filter's response test at 16 kHz → [soak-findings.md](soak-findings.md)
      (0 of 2 steps done)
- [ ] **Piano voice**: a piano fitted from recordings in the wavetable synth: a spectral comparison tool, exponential
      envelopes, inverse-FFT tables from measured spectra, a fitted inharmonicity curve, independent stretch tuning and
      overtone groups, hammer noise and unison strings → [piano-voice.md](piano-voice.md) (2 of 10 steps done; open
      questions wait for the owner)
- [ ] **Instruments**: instruments with exact harmonics before the piano: organ, harpsichord, a body-resonance filter, winds,
      string ensemble, brass and choir → [instruments.md](instruments.md) (0 of 6 steps done; ideas recorded, not yet
      planned in detail)

**Archived** (copies of finished plans of music-synthesis that the code cites; never edited but to fix links):
[phase-0.md](archive/phase-0.md), [player.md](archive/player.md), [synth-sounds.md](archive/synth-sounds.md),
[synth-polish.md](archive/synth-polish.md), [test-speed.md](archive/test-speed.md). They name that repository's crates and
documents as they were then.

## How plans work

**Every plan starts with a header** that links up and gives its status:

```markdown
> **Parent:** [plans/README.md](README.md) · **Index:** [plans/README.md](README.md)
> **Status:** Not started | In progress (step X.Y) | Done · **Last updated:** YYYY-MM-DD
```

- `- [ ]` means open and `- [x]` means done. A step's checkbox is ticked only when every acceptance item under it is ticked.
- **The commit that completes a step** ticks its boxes, updates its plan's status line, and updates "Current state" and the
  plan's entry above. So at any commit, the plans describe exactly what has been done.
- **If the implementation departs from a plan,** update the plan in the same commit, and say why in the commit message.
- **A known failure** names its plan and step after `#` (docs/testing.md, "Known failures"); the commit that adds one adds
  its step to a plan, and the commit that fixes it ticks that step.
- **When every step of a plan is done**, the commit that marks it Done moves it to `plans/archive/` with `git mv` and
  rewrites every link to it.
