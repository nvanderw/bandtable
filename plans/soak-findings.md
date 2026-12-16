# Soak findings

> **Parent:** [plans/README.md](README.md) · **Index:** [plans/README.md](README.md)
> **Status:** In progress (steps F.1 and F.2) · **Last updated:** 2026-12-15

Failures that `cargo xtask soak` finds once [property search](property-search.md) G.4 is in place. Each one is recorded
as a known failure (docs/testing.md, "Known failures") in the commit that adds its step here, and is fixed by that step,
in a change of its own. The owner's choice (2026-12-08): record each failure and keep soaking to find more, rather than
stop at the first.

Both rounds below ran in the music-synthesis repository, before the synth moved here; the commits named are that
repository's, and the variables that replay a round are written with today's names.

## F.1 A stuck note after preset changes

Soak round 2 (`BANDTABLE_PROP_SEED=8589934592 BANDTABLE_PROP_CASES=4096`, on commit 1142ab7) failed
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

## F.2 The filter's drawn response against a sine of three samples a period

Soak round 4 (`BANDTABLE_PROP_SEED=25769803776 BANDTABLE_PROP_CASES=4096`, on commit 1a4c223) failed
`filter_response_matches_render` at random case 3865: the low-pass at 837 Hz with no resonance, measured at 16 kHz, differs
from the drawn response by more than 0.5 dB. Shrunk: `(1, 837, 0, 16000)`.

The drawn response there is about −60 dB, just above the floor under which the test does not compare. The likelier
cause is the test's measurement, not the filter: at 16 kHz and 48 kHz a period is exactly 3 samples, so the samples
fall at nearly the same three phases for the whole run, and their largest magnitude can be as little as cos 30° of the
sine's amplitude (−1.25 dB). Frequencies that do not divide the rate sweep every phase and measure the peak.

- [ ] The cause is confirmed (the filter's output at that setting, against the drawn value).
- [ ] If it is the measurement: the amplitude is measured in a way that does not depend on where the samples fall (for
      example by correlating the output with a sine and a cosine at the frequency), and the line moves to
      `tests/regressions/filter_response_matches_render.txt`. If it is the filter or the drawn formula: that is fixed.
- [ ] `KNOWN_FAILURES` is lowered, and one soak round passes `filter_response_matches_render`.
