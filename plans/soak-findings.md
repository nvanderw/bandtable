# Soak findings

> **Parent:** [plans/README.md](README.md) (side track) · **Index:** [plans/README.md](README.md)
> **Status:** In progress (step F.1) · **Last updated:** 2026-12-08

Failures that `cargo xtask soak` finds once [property search](property-search.md) G.4 is in place. Each one is recorded
as a known failure (docs/testing.md, "Known failures") in the commit that adds its step here, and is fixed by that step,
in a change of its own. The owner's choice (2026-12-08): record each failure and keep soaking to find more, rather than
stop at the first.

## F.1 A stuck note after preset changes

Soak round 2 (`MT_PROP_SEED=8589934592 MT_PROP_CASES=4096`, on commit 1142ab7) failed
`no_stuck_notes_with_preset_choices` at random case 1357, not in the search (the property gives no score). Shrunk:

```text
Scenario { voices: 2,
  notes: [(897, 340, 200, 1, 1), (1414, 891, 200, 0, 1), (1387, 27, 200, 0, 1), (2292, 14, 200, 0, 1)],
  edits: [(0, 0, 111, 55), (1409, 0, 111, 0), (2289, 0, 111, 23)] }
```

Two voices, four notes and three preset choices; the second and third choices fall a few frames after a note starts
(1409 after 1387, 2289 just before 2292). Both causes fixed by [synth-polish P.1](archive/synth-polish.md) were in voice
stealing; this case suggests a third, in how a preset choice treats a voice that has just started or is about to.

- [ ] The cause is found and explained here.
- [ ] The fix lands with the known failure's line moved to `tests/regressions/no_stuck_notes_with_preset_choices.txt` and
      `KNOWN_FAILURES` lowered.
- [ ] One soak round passes `no_stuck_notes_with_preset_choices` with the fix in place.
