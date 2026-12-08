# Synth polish

> **Parent:** [Synth sounds](archive/synth-sounds.md) · **Index:** [plans/README.md](README.md)
> **Status:** In progress (step P.5: the four pads are built and the menu is in sections, the owner's listening is open;
> P.1's page-path check and listening are open; the fixes are done; P.2 closed without a fix, the clicks no longer heard;
> P.3, P.3b, P.4, P.6, P.7 and P.8 done) · **Last updated:** 2026-12-07

Fixes and tuning from the owner's listening check of the presets (2026-12-06). Bugs first, then the sounds.

## What the owner heard

- A single note sometimes sticks on during playback, **a steady tone**, in various presets, tied to no voice; **Stop** clears
  it.
- **Clicking** in the "Marimba I" part with the Bell preset near 9 s of
  `#score=pdmx-classical/mozart/QmeMbPwtPPiSG2atikqZG4vCxPyuuR9bWGmjt5J9rpmv4W&t=12.848&kernel=fejer`.
- Sine waves sound much quieter than the other shapes (Flute, Pure).
- Reed is harsh and buzzing; Strings take a long time to "fill up"; Bass is too low-pass filtered.
- String pad, Lead, Bell and Switched-On are liked as they are; more pads are wanted.

## P.1 The stuck note

A steady tone that is not any voice's note is not an envelope tail (that would fade): a note-off was lost, or a voice's gate
never closed.

- [x] Reproduce it in the synth: `tests/no_stuck_notes.rs` plays random notes on the presets through the real queue (with
      few voices, so voices are stolen) and, in a second property, edits random settings while they sound, as the editor
      does; after the last note and the longest release it asserts that every voice is free and the output silent. The
      first property passes; the second found the cause below within 40 cases.
- [x] Find the cause: a patch switched from Mono or Legato to Poly while a note was held (the Voices choice in the editor).
      `Mono::note_off` removed the note from the patch's stack and so never released its voice, and the settle of a poly
      patch drops its stack without releasing, so the voice sounded a steady tone until Stop. The queue was ruled out (a
      note's on and off are scheduled as one atomic pair).
- [x] Fix it at the cause: `Mono::note_off` releases the voice too when the patch is no longer mono. Regression tests:
      `a_note_held_when_its_patch_is_switched_from_mono_to_poly_still_ends_with_its_note_off` (`tests/mono.rs`) and the
      shrunk case kept in `tests/regressions/`.
- [x] Property: for any sequence of notes (random pitches, patches, frames, voice counts) and edits, once the notes are
      off and the releases have run, the synth is silent and every voice is free. 3,000 cases per property pass at two
      other seeds. (Delay and chorus sends are left out of the edits: their echoes are the effect's tail, not a voice.)
- [x] The owner was changing presets when it happened, which can switch Voices between Poly and Mono or Legato. A third
      property chooses whole presets while notes sound: it fails without the fix (case 33 of 1,500) and passes with it.
- [ ] The same through the page's path (`player.ts` with `schedule.ts` over the real WASM): a seek, a stop and a loop while
      notes sound leave nothing sounding. Not done yet; the owner's stuck note may come from there or from a cause the
      property cannot reach, so the owner listens again before this step is called done.
- [x] **A second cause, found by `cargo xtask soak`** (round 1): `no_stuck_notes_with_edits` failed at random case 2716
      of 4096 (3 voices, 19 notes on four patches, 5 edits). The shrinker ran out of budget at that size (it cannot delete
      a list element: [property-search.md](property-search.md), finding 1 and step G.1); deleting notes and edits by hand
      left 4 notes and one edit, Reed switched to Legato before any note. The cause: a mono note that steals a voice waits
      for the old note to fade out (2 ms), and `VoicePool::sounding` skipped such a voice. A mono note shorter than the
      fade was never released, and started after the fade with nothing to end it; a legato note in that time took a second
      voice and left the first one the same way. Fixed: `sounding` finds the voice by its waiting note's patch, a rest
      releases it, and a legato note replaces the waiting note (planned for its own pitch's tables). Regression tests:
      `a_mono_note_that_ends_while_the_voice_it_stole_fades_out_is_released` and
      `a_legato_note_while_the_voice_it_stole_fades_out_takes_the_waiting_note_s_place` (`tests/mono.rs`), both failing
      without the fix, and the soak case kept in `tests/regressions/no_stuck_notes_with_edits.txt`. The three properties
      pass 4,096 cases at seeds 0 and 7. Without the fix, the shrinker of property-search G.1 brings the case down from
      137 draws to 19: one voice, two notes at 1199 ms (one of 1 ms on patch 3, one of 0 ms on patch 0) and one edit at
      0 ms (patch 3, setting 107, to 25 %), choices `0 1 0 1 1199 0 3 0 0 0 1199 0 0 0 0 0 3 107 25`; that case is kept
      in the same regression file.

Also fixed on the way: an envelope switched off while it released started its release again at every edit of the patch
(`Movers::adopt`), so a knob dragged during a long release kept it going; it now keeps its slope.

## P.2 The clicks in Marimba I

**Closed without a fix (2026-12-06).** After P.3 and P.3b the owner no longer hears the clicks, and closed the step.

- [x] Reproduce in a test: not in the download (below); the live path was not tested.
- [x] ~~Find the cause~~: voice stealing, the FM index cap and a kernel switch are ruled out in the download; nothing else
      was found.
- [x] ~~Fix it, and add a regression test~~: nothing to fix while the clicks cannot be heard.

**What the search found (2026-12-06).** A render of the piece as the download makes it (Fejér, Bell on Marimba
I, the other parts as they start) has no discontinuity near 9 s by a linear-prediction residual: the sharpest events are
the Bell's own 1 ms attacks at each onset. Voice stealing (at most 20 of 24 voices busy; 256 voices change nothing), the
FM index cap and a kernel switch are ruled out, and a 128-frame block costs about 5% of its budget natively. The owner
listened to the render with the Bell as it is and with 4 ms attacks: both sound fine. If the clicks come back, the next
place to look is the page's live path: a test through `player.ts` and `schedule.ts` (seek, loop, kernel from the URL).

## P.3 Equal loudness across the wavetable

A sine peaks at 1 as every shape does, but sounds much quieter than a square or a saw. Equal RMS would not fix it: at a
peak of 1 a sine's RMS (0.71) is already above a saw's (0.58). The difference is the ear's, which hears the harmonics of a
saw in the 2–5 kHz region far more than a lone fundamental.

**The owner's choice (2026-12-06):** every table is scaled to a common **ear-weighted RMS**, its harmonics weighted by the
K-weighting of ITU-R BS.1770 at the frequencies they have in that table's pitch band, so the match holds across the keyboard
and costs nothing while rendering. The headroom comes from **bringing the bright shapes down**: no table rises above
today's peak of 1, and the master or preset levels make up what is lost.

**What a measurement found (2026-12-06), so the choice is open again.** Each frame's level relative to the sine's, at peak
1 as the tables are today, with notes from 27.5 Hz to 3.5 kHz at 48 kHz:

- **K-weighted RMS says the opposite of what the owner hears.** The saw is 1.6 to 3.6 dB *below* the sine and the square
  0.6 to 4.3 dB above. Matching on it would make the saw louder still. An energy meter misses spectral loudness summation:
  energy spread over many critical bands sounds louder than the same energy in one (Zwicker & Fastl, *Psychoacoustics*,
  ch. 8), which is why a sine sounds weak.
- **A bare per-band power law (N′ ∝ E^0.23) is no better.** It puts the saw about 38 dB above the sine, because without a
  threshold of hearing and the spread of excitation between bands, nearly empty bands still add loudness. A sound model
  would be ISO 532-1 (Zwicker's method), which has both, and needs an assumed listening level.
- **Some frames are far quieter than the sine by energy at peak 1**: the flattest Tilt frames (−9 to −30 dB) and the
  brightest Formant frames (−5 to −33 dB at high notes), whose peaks dwarf their RMS. Matching them under "nothing above
  a peak of 1" would turn every other sound down as far, so they either stay quieter or their peaks come down
  (Schroeder phases shared by every frame of a family, which keeps the crossfades between frames exact).
- Sync frames at whole ratios (7 and 8) are silent for notes high enough that no multiple of the ratio fits under Nyquist
  (3.5 kHz at 48 kHz): band-limited and correct, but the morph dips there.

**The owner's second choice (2026-12-06), which replaces the first:**

- **Loudness by ISO 532-1** (Zwicker's method for stationary sounds), our own implementation, computed for each table when
  it is built: the table's harmonics at the pitch band it serves, as one-third-octave band levels at an assumed listening
  level (a full-scale sine at about 70 dB SPL), give its loudness in sones. Every table is scaled to the loudness of the
  sine's table in the same band, and never above a peak of 1: the bright shapes come down.
- **The quiet frames get lower peaks:** the Tilt and Formant families take Schroeder phases (Schroeder 1970), one phase per
  harmonic shared by every frame of the family, so a crossfade between frames is still exactly the table of the
  interpolated spectrum. With their peaks lowered they can reach the common loudness under a peak of 1.

**What ISO 532-1 then showed, and the owner's third choice (2026-12-06).** By the model the sine is the quietest sound at
a peak of 1, by far: a saw needs −14 dB at middle C, a square −17, and every frame of every family comes down too (−27 dB
for a saw at 41 Hz, where a sine is barely audible). So the quiet Tilt and Formant frames reach the target without help,
and the Schroeder phases are dropped. The owner kept a gain **per pitch band** (not one per frame) and chose that the
default master gain **make up the whole cut** of a saw at middle C (13.47 dB), so the bright presets keep their level and
the sine-like ones (Flute, Pure, Organ, Principal) are 8 to 13 dB louder. FM is not under the table rule, so the FM pair
is turned down by the same make-up and Bell is as loud as before (the owner's choice).

**The review's findings and the owner's fourth choice (2026-12-06).** With the gain built into each table's samples, a
voice's level stepped at every switch of table (about 1.5 dB a table for a saw in the bass), so a glide was heard as a
staircase, and the sound editor drew a saw at a quarter of the sine's height. The owner chose to keep the gains **beside
the tables** and have the voice read them **at its own pitch**, interpolated between the reference notes, so the level is
smooth and the tables keep their shapes' peaks. Measured headroom with the full make-up: a four-voice chord at velocity 0.8
peaks at 0.67 to 0.79 on the default patch and Organ, under the limiter's 0.9; only Flute (1.2) and Pure (1.5) go over,
and both sit 5 to 7 dB above Organ at any make-up. The owner kept the **full make-up** and moved the trim of Flute and
Pure to P.4.

The steps:

- [x] Decide the rule with the owner (above); reopened twice by measurements and decided again.
- [x] The loudness model (`wavetable/loudness.rs`): ISO 532-1 stationary loudness from one-third-octave levels, giving the
      standard's test signal 1 (83.296 sone) to within 0.001; a 1 kHz tone doubles in loudness every 10 dB; loudness never
      falls as a level rises (property); spread energy is louder than the same energy in one band.
- [x] ~~Schroeder phases for Tilt and Formant~~: not needed (above).
- [x] Write the rule in docs/synth.md.
- [x] Apply it (`wavetable/leveling.rs`, the builder's scaling row): each table, after the shape's peak scaling, gets the
      gain that gives it a full-scale sine's loudness at its reference note, never above a peak of 1, for the classic
      shapes and the families. A table played above 12.5 kHz and a table of only rounding have a gain of 1. The default
      master gain rises by `WAVETABLE_MAKE_UP_DB`, and the FM pair comes down by as much. A build takes about 14 ms instead
      of 4 (the search costs about 90 µs a table; a render call during a kernel switch still costs at most about 0.4 ms).
- [x] Keep the gains beside the tables (`wavetable/levels.rs`) and read them at the voice's pitch, followed every four
      samples and interpolated in log frequency between the reference notes; each frame of a morph with its own gain, the
      pulse with the square's, a family not built yet with the classic shapes'; the sound editor's drawing without gains.
      Each table also keeps its ceiling, one over its peak, and a read takes the smaller of the gain and the ceiling of
      the table actually read (chosen for the note's reach and at the synth's own rate), so none is read past 1.
- [x] Test: every table of every family, under Dirichlet and Gaussian, read with its gain at its reference note, is within
      0.05 dB of the sine's loudness unless it is at a peak of 1 and still quieter; no table so read exceeds 1; the tables
      keep their shapes' peak rule and the sine's gain is exactly 1; at any family, frame, pitch and rate (44.1, 48 and
      96 kHz) the table read with its gain stays within 1; the gain moves less than 0.0025 a cent of pitch; a
      wave at a level is read with each frame's gain; the make-up is pinned to the saw's gain at middle C. The golden audio
      (`chord_progression.f32`, `presets.f32`) is regenerated.
- [x] The owner listens: the Wavetable knob at an even level, and Flute and Pure against the bright presets (2026-12-06:
      sounds right; the trim of Flute and Pure is in P.4).

## P.3b A floor under the bass cut

**What the owner heard (2026-12-06).** In Joplin's Maple Leaf Rag with the Fejér kernel, the bass part on Pure is much louder
than on Brass, but the treble part is not. The cause: by ISO 532-1 alone a saw comes down about 27 dB at 41 Hz against
14 dB at middle C, because a low sine is barely audible and almost all of a bass saw's loudness is in its upper harmonics.
Brass's low-pass (600 Hz, key tracking 0.4, about 345 Hz at C2) removes exactly those, leaving a saw cut for brightness it
no longer has, while Pure, a sine, keeps its gain of 1 and the 13.47 dB make-up. In the treble the cut is smaller and the
filter opens with the key, so the two match.

**The owner's choice (2026-12-06):** limit the bass cut (one of three: a floor, a gain curve per preset, or leveling each
note after its filter). Applied per frame, so the rule is unchanged from middle C up and the make-up still holds: below
middle C no table is read with a smaller gain than its frame's table at the first reference note below middle C (210 Hz).

- [x] The floor in `wavetable/levels.rs`, applied where a gain is read (the stored gains stay as the rule gives them): a
      Fejér saw at 41 Hz comes down 15.3 dB instead of about 27, against 14.4 at middle C; a square 16.1 against 14.8.
      Tests: below middle C a falling frame reads the floor's gain at every table and a rising one keeps its own, middle C
      and above read as stored, and the leveling test checks the stored gains; the rest of the synth's tests pass.
- [x] Docs: the bass floor in docs/synth.md.
- [x] The owner listens: Maple Leaf Rag's bass on Pure against Brass, Bass and Switched-On (2026-12-06: "sounds so great
      overall").

## P.4 Preset tuning

- [x] **Bass:** raise the base cutoff and send more of the filter envelope to it: 260 to 450 Hz (about 260 Hz at C2 with
      its key tracking, instead of 150), and the envelope from 0.35 to 0.5 (a peak of 4 octaves instead of 2.8).
- [x] **Reed:** add a gentle low-pass to tame the buzz: 2.5 kHz, resonance 0.1, key tracking 0.5.
- [x] **Strings:** shorten the attack and let a little filter opening carry the swell: attack 0.12 to 0.06 s, through a
      1.8 kHz low-pass (key tracking 0.5) that envelope 1 opens by 1.2 octaves.
- [x] **Flute and Pure:** bring them down to the other presets' loudness (5 to 7 dB above Organ after P.3), so a
      four-voice chord stays under the limiter (P.3, the owner's fourth choice): envelope 1 raises their level to 0.56
      (−5 dB) and 0.45 (−7 dB). Their C major chord at velocity 0.8 peaks at 0.66 and 0.67, from 1.2 and 1.5, under
      Organ's 0.76. A new test, `tests/preset_headroom.rs`, holds every preset's chord under 0.85.
- [x] Regenerate `tests/fixtures/audio/presets.f32` only for presets that changed, saying so in the commit: of the presets
      it pins (String pad on), only Bass changed; the other segments differ by float rounding (3e-8).
- [x] The owner listens again to Bass, Reed, Strings, Flute and Pure (2026-12-07: sounds good).

## P.5 More pads

- [x] Agree with the owner what pads to add (2026-12-06): all four of a **warm saw pad** (detuned unison saws, a slowly
      opening low-pass, chorus), a **glassy sync pad** (the Sync family swept by a slow LFO, with the delay), a **formant
      choir pad** (the Formant family moving between vowels, a slow attack, reverb) and a **soft FM pad** (two-operator FM
      at a low index, a slow attack, chorus).
- [x] Build them as presets (the table in `patch/presets.rs`), pinned in the golden file `presets.f32`, with alias checks.
      Done (2026-12-07), appended to `PRESETS` so the reference of the others stays bit for bit: **Warm pad** (six saws
      14 cents apart, spread 0.9, a 700 Hz low-pass that a 1.5 s envelope opens by 1.6 octaves and a 0.15 Hz LFO stirs),
      **Glass pad** (the Sync family around a ratio of 3.8, swept by a 0.2 Hz LFO, three copies), **Choir pad** (the
      Formant family moving between "oh" and "ah" at 0.12 Hz, three copies, a 5 Hz vibrato of 7 cents that fades in over
      1 s) and **Soft FM pad** (an FM pair at ratio 2 and index 0.6, raised by a slow envelope, at a level of 0.6 over two
      sine copies 6 cents apart: at a level of 1 the copies would be silent, as the pair is not copied). Each has a slow
      attack and a long release. A preset holds no effect sends (synth-sounds S.9), so the chorus, delay and reverb of
      the plan are the mixer strip's. Their chord peaks (`preset_headroom.rs`) are 0.23, 0.46, 0.44 and 0.62, under the
      limiter. An alias test per pad holds it still (its envelopes at full sustain, its LFOs and drift off)
      under every kernel, at C2 and C8, or at C8 only for the Glass and Choir pads, whose families' own tests cover
      the bass. `no_stuck_notes` now sets only the four patches its notes use: setting all sixteen built the Sync and
      Formant families for every case, and the run went from 10.9 s to 19.3 s. With that fixed the pads cost
      about 1.0 s (11.9 s against `main`'s 10.9 s, back to back), which property-search G.4 wins back with the rest.
- [x] The preset menu in sections (the owner's choice): each preset names its group in the Rust table, codegen carries it
      to the page, and each mixer strip's `<select>` shows one `<optgroup>` per group, in this order. **Organ:** Organ,
      Flute, Principal, Reed. **Orchestral:** Strings, Brass. **Pads:** String pad, the warm saw, glassy sync and formant
      choir pads. **Synth:** Bass, Lead, Switched-On, Pure. **Bells:** Bell and the soft FM pad.
      Done (2026-12-07): `mt_synth::PresetGroup` names the five sections and each `Preset` its own; codegen writes
      `PRESET_GROUPS` and a `group` on each of `PRESETS`; `web/src/timbre/preset-menu.ts` builds the one menu that the
      mixer strip and the sound editor's toolbar both show, "Custom" first and then the sections. Within a section the
      menu keeps the table's order, so **Pure comes first in Synth**, before Bass: moving it to the end would reorder
      `PRESETS`, which the golden file and the stored `no_stuck_notes` cases index. The order of the table is the order
      sounds were added, and a menu order of its own is left until the owner asks for it.
- [ ] The owner listens to them.

## P.6 The reverb decays too slowly when its two decay times differ greatly

Found by the reverb property `any_settings_stay_finite_and_die_away` at 2048 cases per property (plans/archive/test-speed.md,
the deep run). With low decay 6.31 s, high decay 0.1 s, size 1.37, pre-delay 0.04 s and level 0.33 (choices
`0 85 159 0 102 222`), the tail of a burst falls only 60.0 dB in twice the low decay time, where about 120 dB is expected.
The one-pole loop filter in `Reverb::tune` had the right gain at DC and at Nyquist; the cause, and the measured decay
times, are below.

- [x] Find the cause: measure the decay per frequency band of that case, and over a sweep of the high/low decay ratio.
      Found (2026-12-07): the one-pole filter had gain `low` at DC, but at DC it also delays by a1/(1 − a1) samples, and
      the design ignored that delay. When `high` is far below `low` the pole nears 1: on the longest line of this case
      (200 samples at the property's 2 kHz) a1 = 0.9978, a delay of about 450 samples, so the loop's slowest pole, from
      r^(L−1)·(r − a1) = b0, rings for 20.3 s where 6.31 s was set. The filter's delay in samples does not depend on the
      sample rate, but the line's length does, so at 48 kHz the same setting rang 6.52 s (3 % long) and at 8 kHz 8.87 s.
      A simulation of the network over high decays from 6.31 to 0.1 s at 2, 8 and 48 kHz (the T60 of the tail) agreed.
- [x] Fix it, or limit the ratio the settings accept if the one-pole filter cannot do better, with the owner's choice.
      Fixed without a limit, so no choice was needed: `Reverb::tune` keeps the gain `high` at Nyquist and places the pole
      so that the loop's real pole is exactly r = low^(1/L), a1 = (low − high)/(low/r + high), b0 = high·(1 + a1). In the
      simulation every setting of the sweep then decays in 6.31 to 6.32 s at 2 and 48 kHz. For ordinary ratios a1 moves
      by about 1e-4.
- [x] Move the case from `crates/mt-synth/tests/known_failures/reverb_any_settings_decay.txt` (where property-search G.8
      put it) to `tests/regressions/`, lower `KNOWN_FAILURES`, and pass a deep run (`MT_PROP_CASES=4096`) of the property.
      `KNOWN_FAILURES` is 0; the deep run passes at seeds 0 and 7.

## P.7 A hard-panned unison copy gets a tiny negative gain

Found by `cargo xtask soak` (round 1, case 3200 of
`every_copy_has_constant_power_and_a_spread_of_zero_puts_them_all_in_the_middle`, counterexample `(2, 1000)`: two copies,
spread 1.0; `MT_PROP_SEED=0 MT_PROP_CASES=4096` replayed it before property-search G.2 changed the random draws, and the line
in `crates/mt-synth/tests/known_failures/unison_gains.txt` replays it now). The copy at the right edge has the angle
`(1 + 1) × π/4`, which in `f32` is just above π/2, so `cosf` gives about −4.4e-8 and the copy's left gain is negative: a
polarity flip about 147 dB down. Inaudible, but the constant-power balance says both gains are ≥ 0. Since property-search
G.3 the property runs every one of its 7,007 cases, and six fail: every count of copies from 2 to 7 at a spread of 1.0. All
six are listed in `unison_gains.txt`; the walk skips exactly those and fails on any other.

- [x] Fix `copy_gains` (clamp the two terms at 0, which keeps the power within the property's 1e-5), and move the six cases
      from `crates/mt-synth/tests/known_failures/unison_gains.txt` (where property-search G.8 and G.3 put them) to
      `tests/regressions/`, lowering `KNOWN_FAILURES` by six. Done (2026-12-07): all 7,007 cases of the property pass.

## P.8 An exponential release restarted a hair above the floor never ends

Found by `cargo xtask soak` (round 1 after property-search G.2, case 1683 of `envelope_exponential_levels_and_idle`;
replay with `MT_PROP_SEED=0 MT_PROP_CASES=4096`). Shrunk: an exponential envelope at a sustain of 40 %, three note-ons, a
note-off and 22 samples of its 22-sample release, which leave the level at 1.00000034e-4, just above the −80 dB floor
that ends a release. A second note-off then computes `powf(FLOOR / level, 1 / 22)`, which rounds to exactly 1.0 in `f32`:
the level never falls, the release never ends, and the voice is never free. `release_over` from a voice steal does the
same to a voice that is releasing. The decay has the same form (`begin_decay`), though there a ratio of 1 only holds a
level that is already at the sustain.

- [x] Fix `release_over` (and `begin_decay` if the same can happen there) so that a stage whose ratio rounds to 1 ends at
      once, with a unit test of that level. Done (2026-12-07): a release whose ratio is not below 1 falls to silence in one
      sample, which also covers a level at the floor (the old special case), and
      `an_exponential_release_a_hair_above_the_floor_ends_at_once` checks the shrunk level. `begin_decay` is left as it is:
      it always starts at a level of 1, so its ratio rounds to 1 only for a sustain within about 1.4 % of 1 (5 s at
      96 kHz), where the level holds 0.13 dB above the sustain, the stage stays Decay, and a note-off still releases it.
      Nothing is left sounding, and a linear decay over the same gap stalls the same way.
- [x] Move the case from `crates/mt-synth/tests/known_failures/envelope_exponential_levels_and_idle.txt` (where
      property-search G.2 put it) to `tests/regressions/`, lowering `KNOWN_FAILURES`.

## Acceptance

- [ ] No stuck notes: the property in P.1 holds and the owner no longer hears one over a long listening session.
- [ ] The Bell on Marimba I plays without clicks, live and in the download.
- [ ] `cargo xtask check` and `cargo xtask e2e` pass; docs/synth.md describes the loudness rule; the plan index is updated.
