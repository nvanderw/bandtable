# Piano voice track: a piano fitted from recordings, in the wavetable synth

> **Parent:** [plans/README.md](README.md) · **Index:** [plans/README.md](README.md)
> **Status:** In progress (V.3 and V.4 done; step V.1 next; open questions below wait for the owner) · **Last updated:**
> 2026-12-15

This track gives the synth a piano. It measures recordings of a real piano, builds wavetables from what it measures, and scores
the result against the recordings with a comparison tool of our own. Two independent settings recover what a plain wavetable
cannot play: the stretched tuning of a piano and the sharp overtones of its strings. Easier instruments, which have no sharp
overtones, are recorded in [instruments.md](instruments.md); its open question 1 may move V.1 to V.5 there. Pieces shared with
the other synth tracks (envelopes, filter, unison, noise, modulation) are each built once; see
[synth-sounds.md, "Shared building blocks"](archive/synth-sounds.md#shared-building-blocks).

## Decisions taken with the owner (2026-12-04)

- **Stay with wavetable synthesis.** Tables are built from band-limited harmonic amplitudes by an inverse FFT, so a measured
  piano spectrum is just another input to the builder. A bank of decaying sines (modal synthesis) and a waveguide string model
  are out of scope for this track.

- **The known limit.** A table repeats one cycle, so every overtone it plays is an exact multiple of the fundamental. A piano
  string's overtones run sharp: overtone n sounds at n·f₀·√(1 + B·n²) (Fletcher, Blackham & Stratton 1962), with B from about
  10⁻⁴ in the middle of the keyboard to 10⁻² at the top. No filter after the oscillator can move a frequency.

- **Two independent settings recover part of it**, each a patch setting with an off value that is today's sound bit for bit:
  1. **Stretch tuning** moves each note's fundamental (one factor per note).
  2. **Overtone groups** play the overtones in up to six groups, each from its own table at its own slightly sharp rate (one
     factor per group).

  Group g of a note sounds at f_temperament(note) × s(note) × r_g(note), so either can be off while the other is on.

- **Stretch belongs to the instrument, not the temperament.** It is a synth patch setting computed from the frequency the
  synth receives, never a change to a host's temperaments, which keep octaves exactly 2:1 (music-synthesis holds that as a
  law; plans/archive/player.md, P.11). A piano tuned in meantone still has wide octaves.

- **Measure what can be measured; search only the rest.** One fitted curve, B for every key, drives both settings. The stretch
  is derived from B by a tuning rule, not read off the Railsback chart; the recorded piano's own fundamentals check the
  derivation. The overtone groups and their rates are computed exactly, not searched. A search tunes only what cannot be
  measured: hammer noise, detune between unison strings, release times and a small overall correction.

## Open questions for the owner

1. **Which recordings?**
   - **University of Iowa MIS piano** (recommended): every key at pp, mf and ff, recorded in an anechoic chamber, so there is
     no room to fit out. Its terms of use must be read and recorded before download.
   - **Salamander Grand Piano** (CC BY 3.0): 16 velocity layers, every third key, with the room in the recording.

   Neither license is in the fixed list of music-synthesis's
   [data rules](https://github.com/nvanderw/music-synthesis/blob/main/docs/data.md), so the chosen one adds an ID there. The
   fitted numbers ship inside `bandtable`, so they are a derived artifact that carries a license set and an attribution,
   which this repository must then state too (its own license is not chosen yet).

2. **Which tuning rule derives the stretch?** An overtone-pair rule (recommended first: simple and easy to test) or
   entropy-based tuning (Hinrichsen 2012). See V.7.

3. **How does velocity change the tone?** Separate frames per dynamic layer (three times the table memory) or one set of frames
   plus a velocity-driven brightness. V.5 measures both and proposes one.

4. **Where do the recordings and the fitting code live?** The plan was written when the synth was part of music-synthesis,
   whose manifest, fetcher with checksums and `data/` directory already handle licensed files that are never committed; the
   fitting code was to be a new crate there (a few thousand lines of measurement and fitting) or a module of its CLI. Since
   the synth is its own repository (2026-12-15), the choice is between fitting there and bringing only the fitted numbers
   here (recommended: no fetcher and no licensed data here), and a tool crate in this repository with a fetcher of its own.
   The steps below call it "the fitting crate".

5. **Which noise generator does the synth use for the hammer?** Decided with the owner on 2026-12-04
   ([synth-sounds.md, decision 7](archive/synth-sounds.md#decisions-taken-with-the-owner-2026-12-04)): a small generator of our
   own in `bandtable`, built in synth-sounds S.3, because audio noise needs no cryptographic quality and ChaCha8 lives only in
   `bandtable-proptest` (test support). Each note is seeded from a synth seed, its key and its start frame, so rendering stays
   deterministic and does not depend on voice allocation. See V.9.

## How to work through this plan

- One `cargo xtask check`-green commit on `main` per step. The commit ticks the step's boxes and updates this status line
  and [plans/README.md](README.md).
- **Dependencies.** Only `rustfft`, already approved as a math library (the owner, 2026-11-25), in the fitting code; and in
  `bandtable` only if it builds under `no_std` + `alloc`, else a radix-2 real inverse FFT of our own (V.4). The audio file
  reader is ours, because audio file formats are ours.
- **Data.** Recordings go in a `data/` directory beside the fitting crate (open question 4), are recorded in a manifest with
  checksums, and are never committed. Only the fitted numbers are committed.
- **A held-out split.** Before any fitting, a fixed set of keys (for example every fourth recorded key) is held out. Fitting
  uses the other keys; the held-out keys are only scored and reported. Nothing is tuned on them
  (as in music-synthesis's [evaluation rules](https://github.com/nvanderw/music-synthesis/blob/main/docs/evaluation.md)).
  Held-out keys fall between the fitted keys, so their score is also the test
  of how well the fitted values interpolate across the keyboard.
- **Today's sound stays.** Every new setting goes into the one patch table (`crates/bandtable/src/patch/params.rs`) and through
  `cargo xtask codegen`. Its default is today's sound bit for bit, so the golden audio files do not change until a step says
  why they do.
- **Real time.** Nothing new allocates while rendering (docs/synth.md). Tables are built at startup or in the background a few
  rows per render call, as the kernel switch does.

## Steps

- [ ] [V.1 Recordings and the held-out split](#v1-recordings-and-the-held-out-split)
- [ ] [V.2 The comparison tool and a baseline](#v2-the-comparison-tool-and-a-baseline)
- [x] [V.3 Exponential envelopes](#v3-exponential-envelopes) (done by the synth sounds track, 2026-12-05)
- [x] [V.4 Tables from any spectrum, by inverse FFT](#v4-tables-from-any-spectrum-by-inverse-fft)
- [ ] [V.5 Piano frames: a harmonic piano](#v5-piano-frames-a-harmonic-piano)
- [ ] [V.6 The inharmonicity curve](#v6-the-inharmonicity-curve)
- [ ] [V.7 Stretch tuning](#v7-stretch-tuning)
- [ ] [V.8 Overtone groups](#v8-overtone-groups)
- [ ] [V.9 Hammer, unison strings and release](#v9-hammer-unison-strings-and-release)
- [ ] [V.10 The Piano preset and the check by ear](#v10-the-piano-preset-and-the-check-by-ear)

V.2 needs V.1. V.3 can come at any time. V.5 needs V.2 and V.4. V.6 needs V.2. V.7 needs V.6. V.8 needs V.5 and V.6. V.9 needs
V.5. V.10 comes last.

**Exit criterion.** On the held-out keys, at every dynamic layer, the Piano preset scores better than every current preset on
the spectral loss of V.2; the separate gains of stretch tuning (V.7) and overtone groups (V.8) are measured and recorded, even
if one is zero; render cost and WASM size stay within budget; and the owner has listened and accepts it.

---

## V.1 Recordings and the held-out split

- Read the chosen source's terms of use, record the URL and date, and add its license ID to the fixed list of licenses.
- A manifest row for the source and one row per file with its checksum, fetched into `data/` (open question 4).
- Name every file by key, layer and source; record the held-out keys in the manifest so the split is fixed and committed.

### Acceptance

- [ ] The license is verified and recorded; the license audit of the repository that holds the data passes.
- [ ] The fetcher fetches every file and verifies its checksum.
- [ ] The held-out keys are recorded, and every later step reads the split from the manifest.

## V.2 The comparison tool and a baseline

**What is compared.** Not raw waveforms: their difference depends on phase, and a piano's sharp overtones drift in phase
against each other within a few cycles, so even a perfect copy would score badly.

- **The main loss** is a multi-resolution spectrogram distance: Hann-windowed STFTs at 256, 1,024 and 4,096 samples, hop a
  quarter of the window, log magnitude on a perceptual band scale (ERB), L1 distance plus spectral convergence. Short windows
  judge the attack, long ones the overtones.
- **Measures that explain the loss:** the loudness envelope in dB; the fade rate of each of the first 20 overtones; the
  spectral centroid over time; the error in the first 30 ms.
- **Alignment.** Onsets found by energy rise; each note normalized by its peak loudness, because loudness against velocity is
  fitted on its own. Stereo recordings are compared as their mid channel. The synth renders at the recording's sample rate.
- Notes are compared until they fall 60 dB below their peak or for 3 s, whichever comes first.

**Code.**

- A reader for the source's audio format (PCM WAV, and AIFF if the source ships it), total and fuzzed like every reader of
  untrusted bytes.
- The fitting crate (open question 4): onset detection, STFT, band scale, the loss and the measures. It renders single notes
  with `bandtable` directly.
- A command `timbre score <patch or preset> [--keys ...]` prints the loss and the measures per note, per register (bass,
  middle, treble), per layer, for the fitted and held-out keys separately.

### Acceptance

- [ ] Properties: the loss of a signal against itself is 0; it is symmetric; it does not change when a pure tone's phase
      changes; a gain change moves only the level terms.
- [ ] A synthetic check: a sum of sines with known stretch and fade rates is measured back within stated tolerances.
- [ ] The baseline: the loss of today's six presets on every key and layer, summarized in this plan (the full report is not
      committed, because it is derived from licensed data).

## V.3 Exponential envelopes

A piano note fades along a straight line in dB; a linear fade in amplitude sounds wrong even when its length is right.

This step is done by the synth sounds track, right after its S.0 (the sound editor), because its filter envelope needs it;
that plan also adds the choice settings the curve is the first of
([synth-sounds.md](archive/synth-sounds.md#exponential-envelopes-and-choice-settings-piano-voice-v3)).

- A per-envelope **curve** setting (a choice): linear (default, today's sound) or exponential. Exponential decay and release
  fall linearly in dB to −80 dB and then end. The attack stays linear.
- Added to both envelopes of every patch through the patch table and codegen; presets keep linear.

### Acceptance

- [x] Properties: linear output is unchanged bit for bit; an exponential stage is monotone and falls by equal dB in equal
      times; retriggering from any level starts from that level (no click); every note reaches idle.
- [x] Golden audio unchanged.

**Done as built:** `Curve` and `AdsrConfig::curve` in `crates/bandtable/src/envelope.rs`; `amp_curve` (14) and `morph_curve`
(15) in the patch table; `ABI_VERSION` 6. An exponential release takes `release_seconds` to fall from the level at note-off to
the −80 dB floor, as the linear one takes it to fall to zero, so the time is the same in both curves and the dB per second is
lower when released from a lower level. A sustain slider moved on a held note still glides linearly. Rounding can leave the
last sample of the release a hair above the floor, so the release ends within one sample of its time.

## V.4 Tables from any spectrum, by inverse FFT

Today each table is built by adding one harmonic at a time over 4,096 samples (`wavetable/builder.rs`), about 2 million
multiply-adds for a table of 500 harmonics. A piano needs hundreds of tables, so this step builds a table with one real inverse
FFT instead (about 50 thousand operations).

- **A spectrum type**: an amplitude per harmonic plus a **fixed phase per harmonic** shared by every spectrum. With shared
  phases, crossfading two tables is exactly interpolating each harmonic's amplitude, so a morph between frames never dips. The
  phases are a spread (Schroeder-style) rather than all zero, to keep peaks low.
- The kernel weights (P.13) multiply the amplitudes before the inverse FFT, so every kernel works for every spectrum, and the
  incremental build (one row is one inverse FFT) still lets a kernel switch run in the background.
- **Table length follows content**: a table holding at most M harmonics is 8·M samples, rounded up to a power of two, at least
  64, at most 4,096. This keeps the table Nyquist limit (docs/synth.md) and makes treble and low-group tables small. The
  oscillator reads phase as a fraction of a cycle, so tables of different lengths crossfade freely.
- The four classic shapes move to the new builder. The old summation stays only in tests, as the oracle.

### Acceptance

- [x] Properties: for random spectra and every kernel, the inverse-FFT table equals the summed table within 1e-6 (the test
      holds it within 1e-9 for the transform alone; the built tables are within 1e-6 of the old sum); both Nyquist limits hold
      (a table holds nothing above its highest harmonic; none above 512); crossfading two tables equals the table of the
      interpolated spectrum; the incremental build equals the eager one bit for bit.
- [x] Golden audio within its tolerance: neither golden file (the chord progression, the synthesizer presets) needed
      regenerating, so no sample moved by more than 1e-5; docs/synth.md's note on the Dirichlet tables is updated.
- [x] The startup build time and table memory are measured and recorded (below).

**Done as built:** `wavetable/synthesis.rs` (the radix-2 transform of our own, with twiddle factors and scratch allocated once
in `TableBuilder::new`) and `builder.rs`, whose row is now one table's transform or one table's scaling (224 rows for every
kernel, where a tapered build took 5,000 to 8,000 and Dirichlet's running sum 1,700); `BUILD_ROWS_PER_RENDER` is 4, a switch
takes 57 blocks (0.15 s at 48 kHz, was 0.9 s), and its worst block is about as heavy as before (33 to 47 % of the budget with
the worst-case voices playing, against 30 to 45 %). **Measured** (native release, 48 kHz): building all 112 tables takes
**4.1 ms for every kernel** (a table about 36 µs), against 1.7 ms for Dirichlet's running sum and 6.3 ms for a tapered kernel
before, so the default kernel's startup is slower by 2.4 ms and the tapered ones faster. In WASM (Node's V8, the built module),
`synth_new`, which builds the default kernel's tables, takes **6.7 ms, from 2.7 ms**; the module is 163,906 bytes, from
164,193. Memory: the tables are unchanged (112 × 4,097 `f32`, 1.83 MB); the builder's scratch is 0.92 MB of `f64` plus 98 KB
for the transform, 66 KB more than the running sum's.

**Departures, deferred to V.5, where the first spectrum that needs them arrives:**

- **Table length follows content** is not built: every table is still 4,096 samples. Shorter tables would change the
  oscillator's lookup (the pulse's quarter-cycle shift, the band crossfade and the guard sample all assume one length), and
  nothing reads a short table until the piano's zones and groups exist. V.5 does it with them.
- **A spectrum type with spread (Schroeder-style) phases** is not built: the four classic shapes are sine series, so they
  already share one phase per harmonic, which is all the crossfade property needs. A spectrum whose waveform is not a classic
  shape brings its phases with it in V.5; today's `Synthesis::table` takes any amplitude function.

## V.5 Piano frames: a harmonic piano

**Frames.** For each fitted key and layer, the tool cuts the note into about 8 to 10 frames, spaced evenly in log time from the
onset (dense in the attack, sparse in the tail). In each frame it finds the peak of every overtone near its sharp frequency,
not exactly at n·f₀, and reads its amplitude. Each frame is normalized; the loudness is carried by an exponential amplitude
envelope fitted from the same note, so the morph never changes the level.

**Zones.** The keyboard is split into zones (about every 3 to 6 semitones, chosen by the held-out loss). A note uses its
nearest zone's frames; a crossfade between neighboring zones is added only if the measurements show an audible step.

**In the synth.**

- A patch setting **source**: the classic shapes (default) or the piano frames. With the piano source the morph position is a
  **frame clock** computed once per block from the time since note-on, so the frames are passed at the times they were
  measured.
- The fitted data is a compact committed binary file (amplitudes in dB as 8-bit values in 0.5 dB steps, overtones below −90 dB
  dropped), with a versioned header naming the source, license, date and the command that wrote it. `Synth::new` parses it
  once; its format is documented in docs/synth.md.
- Only the ladder tables a zone can use are built, at their content-sized length (V.4).

**Budgets.** Table memory, the added WASM bytes, the startup build time and the render cost of a full voice pool
(`examples/render_budget.rs`) are measured and recorded, with the budget agreed with the owner in this step. If they are too
large, the levers are fewer zones, fewer frames, and one velocity layer plus brightness (open question 3).

### Acceptance

- [ ] Properties: every frame's table obeys both Nyquist limits; the frame clock is monotone and reaches the last frame;
      the source setting at its default leaves today's output bit for bit.
- [ ] The harmonic piano beats every current preset on the held-out keys (V.2's loss), per register and layer; the numbers
      are recorded here.
- [ ] The budgets are measured, agreed and checked (the WASM size check in `cargo xtask check` passes).

## V.6 The inharmonicity curve

- **B per note, by linear regression.** From the measured overtone frequencies, (f_n / n)² = f₀² + f₀²B·n² is a straight line
  in n², so a loudness-weighted least-squares fit gives f₀² as its intercept and B as slope ÷ intercept. Overtones near the
  noise floor are left out.
- **B across the keyboard.** log B against key number is fitted as two straight pieces meeting at a fitted break: the wound
  bass strings and the plain strings behave differently.
- The fitted curve goes into the committed data file of V.5.

### Acceptance

- [ ] On synthetic notes of known B and f₀, both are recovered within stated tolerances.
- [ ] The curve's error on the held-out keys is reported, per register.

## V.7 Stretch tuning

- A patch setting **`stretch`**, 0 to 1.5: 0 is off (today's sound), 1 is the piano. The synth multiplies the frequency it
  receives by s(note)^stretch, where s is computed from log₂(f / 440), so it combines with every temperament of P.11.
- **s comes from B, not a chart.** Starting from A4, each octave is tuned outward so that a chosen pair of overtones coincide,
  using the fitted B: for example the 4th overtone of the lower note on the 2nd of the upper (a 4:2 octave) in the middle, and
  wider pairs such as 6:3 in the bass (open question 2 decides the rule; entropy-based tuning, Hinrichsen 2012, is the
  alternative). Because s is derived from B, scaling B in V.8 widens the stretch to match, as a real tuner would.
- The recorded piano's own fundamentals, which its tuner already stretched, check the derivation; they are not fitted.

### Acceptance

- [ ] Properties: `stretch` = 0 leaves output bit for bit; s(A4) = 1; s is monotone in pitch above and below A4; the octaves it
      gives make the chosen overtone pair coincide within 0.1 cent.
- [ ] The derived curve is compared with the recorded fundamentals on every key, and the difference is reported in cents.
- [ ] The gain in V.2's loss on the held-out keys is recorded, per register.

## V.8 Overtone groups

- Patch settings **`overtone_groups`**, 1 to 6 (1 is today's single table), and **`inharmonicity`**, 0 to 2 (a factor on the
  fitted B: 0 is harmonic, above 1 exaggerates).
- **Group rates, in closed form.** For a group of overtones, the loudness-weighted squared error in cents is smallest when the
  group plays at the weighted mean of its overtones' sharpness in cents.
- **Group boundaries, exactly.** The best split of overtones 1…N into K consecutive groups, by the same error, is found by
  dynamic programming (N ≤ 512, K ≤ 6: microseconds). It runs per zone at table build time, with the fitted B.
- Each group gets its own tables, holding only its overtones (small tables for the low groups, V.4); a voice reads K tables.
- Changing `overtone_groups` needs new tables, so it reuses the kernel-switch path (build in the background, then crossfade).
  Boundaries are fixed per group count, so changing `inharmonicity` only changes the rates and glides live like any slider.

### Acceptance

- [ ] Properties: the groups partition the overtones (each in exactly one group); every group's tables obey both Nyquist
      limits at its own playback rate; the dynamic programming equals brute force on small N; the error never rises as K grows;
      `overtone_groups` = 1 or `inharmonicity` = 0 gives today's harmonic output.
- [ ] Render cost of a full voice pool at K = 6 is measured and within the V.5 budget.
- [ ] The gain in V.2's loss on the held-out keys is recorded for K = 1, 3 and 6, per register.

## V.9 Hammer, unison strings and release

- **Hammer noise**: a short burst of filtered noise at note-on whose level, decay and cutoff follow velocity and key. The
  noise source and filter are the shared ones (synth-sounds S.3 and S.1), seeded per note from a synth seed so rendering
  stays deterministic (open question 5).
- **Unison strings**: two or three copies of the note detuned by about ±1 cent, for the beating and two-stage decay of coupled
  strings (Weinreich 1977), using the shared unison of synth-sounds S.2. This multiplies the table reads of V.8, so it is
  costed against the same budget.
- **Release**: the damper's release time by register; the top strings of a piano have no dampers and ring on.
- **The search.** The settings above, plus a small overall correction to B, are tuned on the fitted keys by a deterministic
  pattern search (Hooke & Jeeves 1961), which needs no random numbers. Its result and the held-out score are recorded.

### Acceptance

- [ ] Properties: with these settings off, the output is unchanged bit for bit; noise is identical for the same seed and
      differs between seeds; the noise filter is stable for every setting in range.
- [ ] The search's improvement on the fitted keys and its score on the held-out keys are recorded.

## V.10 The Piano preset and the check by ear

- A **Piano** preset with every fitted value; the page's timbre panel gets the new settings from the generated table.
- docs/synth.md describes the frames, the stretch, the groups, the data file and the budgets.
- The WAV download carries the new settings through the existing `sound=` parameter, since they reach the synth through the
  transport.

### Acceptance

- [ ] Playwright: choosing the Piano preset changes the sound sent to the synth and the download link.
- [ ] The exit criterion above is measured and recorded.
- [ ] The owner listens to the Piano preset, with each of stretch and groups on and off, and accepts it.
