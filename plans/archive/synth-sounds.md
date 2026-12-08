# Synth sounds track: synthesizers that sound like synthesizers

> **Parent:** [plans/README.md, "Side tracks"](../README.md#phases) · **Index:** [plans/README.md](../README.md)
> **Status:** Done (all 11 steps; the owner accepted the presets on 2026-12-07) · **Last updated:** 2026-12-07

The [Piano voice](../piano-voice.md) and [Instruments](../instruments.md) tracks imitate acoustic instruments and score
themselves against recordings. This track does the opposite: it aims for the classic character of synthesizers (filter sweeps,
detuned stacks, pulse-width chorusing, FM bells, glide), with no recording to match. The project's rules still hold: no
aliasing, nothing allocated while rendering, every setting in the one patch table and smoothed, and today's sound the default,
bit for bit. It is a **side track, not a roadmap phase**.

A voice grows from 14 settings to about 60, so the page grows with it: a sound editor docked beside the piano roll, compact
knobs, and modulation shown on the controls it moves (S.0, S.3).

## Shared building blocks

Several pieces serve all three tracks. Each is built **once**, in the step named here, and the other plans point to this
table instead of planning their own.

| Block | Built in | Also used by |
|---|---|---|
| Exponential envelopes | [piano-voice V.3](../piano-voice.md#v3-exponential-envelopes), done by this track right after S.0 | Every track |
| Tables from any spectrum, by inverse FFT | [piano-voice V.4](../piano-voice.md#v4-tables-from-any-spectrum-by-inverse-fft) | Instruments (all), S.6 here |
| Resonant filter with its own envelope | [S.1](#s1-resonant-filter) here | Instruments I.3 (body resonances), piano velocity brightness (V.5) |
| Unison: detuned copies with stereo spread | [S.2](#s2-pulse-pwm-and-unison) here | Piano unison strings (V.9), instruments I.5 (string section) |
| Noise source, seeded per note | [S.3](#s3-noise-and-modulation-slots) here | Piano hammer (V.9), organ chiff (I.1), harpsichord thump (I.2), winds' breath (I.4) |
| Modulation slots (envelopes, LFOs, velocity, key) | [S.3](#s3-noise-and-modulation-slots) here | Vibrato (I.4, I.5), dynamics-driven brightness (I.4, I.6) |
| Choice and integer settings in the patch table | piano-voice V.3, done by this track | Every later setting that is a mode or a count |
| The sound editor and its knobs | [S.0](#s0-the-sound-editor) here | Every track's new settings |

This track starts first, so it builds these, in this order: the editor, exponential envelopes, the filter, unison, noise and
modulation.

## The wavetable can do more than it does

Tables are built from a list of overtone amplitudes, so anything that can be written as a spectrum can become a table and be
played without aliasing:

- **Pulse width and PWM come free.** A pulse is a saw minus a phase-shifted copy of itself, so two reads of the existing
  band-limited saw table give a band-limited pulse of any width. Moving the width with an LFO is the classic PWM chorus.
- **Hard sync as a table sweep.** A synced oscillator's waveform at a given ratio has a known spectrum, so a family of tables
  across ratios is swept like the morph. Sync done live is notoriously hard to keep alias-free.
- **Waveshaping and fixed-ratio FM** work the same way: their output spectra are computed ahead and scanned as tables.
- **Designed tables**: formant-like humps, every-third-harmonic spectra, families of spectral tilt.

## Caveats

- **Every nonlinear option can alias**: live sync, ring modulation, FM, drive. Each either becomes a table, as above, or
  carries a limit that keeps it below Nyquist, and `tests/alias_spectrum.rs` grows to cover it.
- **Moving pitch moves the band limit.** Today a note's table is chosen once, at note-on, for its frequency. Detune, pitch
  modulation, glide and drift raise the frequency while the note sounds, which would push the top harmonics of that table
  above Nyquist. From S.2 on, the table follows the pitch (see S.3, "The band limit follows the pitch").
- **"The mix is never waveshaped" stays** (docs/synth.md). Drive inside a voice, before the filter, would be a sound-design
  choice rather than mix clipping, but it still needs oversampling or a table to avoid aliasing; it is not planned here.
- **The chain grows** (S.4): voices → patch gain and pan → the dry mix plus the returns of chorus and delay, each fed by a
  per-patch send → master gain → reverb → limiter. Like the reverb, an effect that nothing is sent to is skipped, so its
  absence changes nothing, bit for bit.

## Decisions taken with the owner (2026-12-04)

1. **Mono and glide follow the voice.** Each musical voice already has its own patch, and in a chorale or a quartet each voice
   is one line, so a mono patch simply follows its voice.
   - **Legato means touching or overlapping.** In a legato line the previous note's note-off and the next note-on fall on
     the *same frame*, and the queue applies the note-off first, so a rule of "overlapping only" would almost never fire. A
     mono patch therefore settles its note-offs only after every event of their frame: a note-on at the same frame as the
     last note-off (or while a note is still held) is legato and glides without retriggering the envelopes; a rest between
     notes retriggers.
   - **Chords in one voice:** the newest note wins; among notes that start on the same frame, the highest. Releasing the
     sounding note returns to the most recent note still held (last-note priority, a fixed stack per patch).
   - Each voice has its own patch, so a piano piece's two hands can differ. Only a score with **more voices than patches** (a
     symphony such as K. 550) is gathered by part (`mt_playback::playback::PatchLayout`; decided with the owner on
     2026-12-05, after a first version gathered every score by part): its strips show one instrument each, a mono patch is
     one line per part, and the chords-in-one-voice rule above also settles two voices on one staff. Scores with more than
     16 parts wrap onto shared patches, which is rare in our corpus and is documented, not solved.
2. **The delay follows the tempo through tempo events in the queue.** The delay time is a note value (1/16, dotted 1/8,
   1/4 triplet, …). The host schedules a sample-exact **tempo event** (seconds per quarter note) wherever the performance's
   tempo changes, through the same queue as the notes, so the page and the WAV render line up exactly. The delay time glides
   to a new value like a tape machine's, so a tempo change never clicks. Quarter notes, not beats, because the tempo map is
   in quarter notes (`mt_core::time::QuarterBpm`) and a beat depends on the meter.
3. **Chorus and delay are fed by per-patch sends.** One chorus and one delay for the whole synth, each fed by a send level on
   every patch (default 0). The soprano can have an echo without the bass. Sends are taken after the patch gain, so mute and
   solo silence the sends too. The reverb stays as it is: global and unchanged.
4. **Modulation is edited on its target.** Each control that can be modulated lists, under it, the routes that move it, with
   a `+` to add one, and its knob shows the range the modulation sweeps. Sources are linked by highlighting: each source
   module carries a badge ("→ 2"), and hovering or focusing it lights up its targets. A small overview grid (sources ×
   targets, cells shaded by signed amount) shows the whole routing and the number of slots used; clicking a cell goes to the
   route. The routing has one level (sources move sound settings, never other sources), which keeps every view honest; if
   sources ever modulate sources, the fixed order velocity, key, random → envelopes → LFOs rules out cycles.
5. **The sound editor is a pane docked beside the piano roll.** The voice cards become compact **mixer strips** under the roll
   (mute, solo, preset, gain, pan, Edit). Edit opens the pane on the right, with a tab per voice in its color and an
   **Effects** tab, which takes the reverb's settings out of the crowded header and adds chorus and delay. On narrow screens
   the pane stacks below the roll. You keep watching the playhead while you edit.
6. **The editor uses compact knobs.** Small rotary knobs: drag up and down, arrow keys, double-click to reset, and Enter (or a
   click on the value) to type a value. They fit about three times as many settings per row as today's sliders and give the
   modulation range a place to be drawn. The mixer strips keep sliders.
7. **Noise comes from a small generator of our own in `mt-synth`** (this also settles piano-voice open question 5). Audio
   noise needs no cryptographic quality, and `mt-proptest`'s ChaCha8 is test support. Each note is seeded from a seed in
   `SynthConfig` mixed with the note's key and start frame, so its noise depends only on the score and never on which pool
   voice it lands in: the page and the WAV stay identical even when voices are stolen.
8. **Order of work.** S.0 (the editor) first, then piano-voice V.3 (exponential envelopes, with the first choice settings),
   then S.1 onward. S.6 needs piano-voice V.4 (the inverse-FFT builder), so it either waits for V.4 or builds it.
9. **Render budget.** The worst case (a full pool of 24 voices at 7 unison copies each, with the filter, every modulation slot
   in use, FM, chorus, delay and reverb) stays under **50 %** of one render quantum (128 frames, about 2.67 ms at 48 kHz). If
   it does not, the maximum number of unison copies comes down, not the pool.
10. **Six modulation slots per patch.** Each is three rows of the patch table (source, amount, target). An empty slot is
    skipped, so slots cost table rows, not render time.

## How to work through this plan

- One branch and one `cargo xtask check`-green commit per step ([docs/git-workflow.md](../../docs/git-workflow.md)). The commit
  ticks the step's boxes and updates this status line and [plans/README.md](../README.md). Piano-voice V.3 is ticked in its own
  plan.
- **Today's sound stays.** Every new setting goes into the one patch table (`mt-synth/src/patch/params.rs`), appended with a
  new number (numbers are never reused or renumbered), and reaches the page through `cargo xtask codegen`. Its default is
  today's sound bit for bit, and every existing preset keeps today's sound, so the golden audio files do not change until a
  step says why they do. A setting that is "off" is skipped, not multiplied by zero, so the output is the same bits.
- **Every step touches the same layers, in this order:** the DSP in `mt-synth` with its property tests; the patch table (or
  the effects table); `crates/mt-synth-wasm` (a new export only where a step says so, and `ABI_VERSION` bumped whenever the
  table or an export changes); `cargo xtask codegen`; the editor module in `web/`; Playwright; docs/synth.md.
- **Real time.** Nothing new allocates while rendering (docs/synth.md): delay memory, slot state and held-note stacks are
  fixed-size and allocated in `Synth::new`. `tests/no_allocation.rs` renders with every new feature on.
- **Aliasing.** `tests/alias_spectrum.rs` grows in every step that can add a partial: pulse widths, detune, pitch
  modulation, FM, sync tables, glide and drift.
- **The download sounds like the page.** New patch settings reach the WAV through the existing `sound=` parameter, because
  they reach the synth through the transport (docs/synth.md). S.4 adds the effects to that document.
- **Cost.** `examples/render_budget.rs` gains a worst-case scenario in S.2 and is re-run in every later step; the result is
  recorded in the step.

## Steps

- [x] [S.0 The sound editor](#s0-the-sound-editor)
- [x] [piano-voice V.3 Exponential envelopes](../piano-voice.md#v3-exponential-envelopes), with choice settings
      ([exponential envelopes and choice settings](#exponential-envelopes-and-choice-settings-piano-voice-v3))
- [x] [S.1 Resonant filter](#s1-resonant-filter)
- [x] [S.2 Pulse, PWM and unison](#s2-pulse-pwm-and-unison)
- [x] [S.3 Noise and modulation slots](#s3-noise-and-modulation-slots)
- [x] [S.4 Chorus and tempo-synced delay](#s4-chorus-and-tempo-synced-delay)
- [x] [S.4b Generic modulators](#s4b-generic-modulators) (added at the owner's request, 2026-12-05)
- [x] [S.5 Two-operator FM](#s5-two-operator-fm)
- [x] [S.6 Sync and designed tables](#s6-sync-and-designed-tables)
- [x] [S.7 Glide and mono mode](#s7-glide-and-mono-mode)
- [x] [S.8 Analog drift](#s8-analog-drift)
- [x] [S.9 Presets and the check by ear](#s9-presets-and-the-check-by-ear)

S.0 comes first and V.3 second. S.1 needs V.3. S.2 needs S.0. S.3 needs S.1 and S.2. S.4 needs S.0. S.5 and S.7 need S.3.
S.6 needs piano-voice V.4. S.8 needs S.2 and S.3. S.9 comes last.

**Exit criterion.** Every step's properties hold; the alias-spectrum test covers every new source of partials; golden audio
is unchanged for every existing preset; the worst case is within the render budget (decision 9) and the WASM size check
passes; the page edits every setting with the editor and the download carries it; and the owner has listened to the
presets of S.9 and accepts them.

---

## S.0 The sound editor

Groundwork for the page, with no new sound: today's 14 settings move into the new editor, so every later step only adds
rows to the table and controls to a module.

**Layout.**

```text
+----------------------------------------+--------------------------+
| header: play, tempo, tuning, ...       |  SOUND               [x] |
+----------------------------------------+ [Sop][Alt][Ten][Bas][FX] |
|                                        | Preset [Organ v] [Reset] |
|             piano roll                 | [Copy sound to all]      |
|                                        | v Wave                   |
|                                        |   (o)  (o)  (o)  (o)     |
+----------------------------------------+ v Envelopes              |
| Sop  [M][S] [Organ v] gain pan  [Edit] |   loudness   /\___       |
| Alto [M][S] [Reed v]  gain pan  [Edit] |   wavetable  /\___       |
+----------------------------------------+--------------------------+
```

- **Mixer strips.** The Voices section under the roll becomes one strip per voice: swatch, name, mute, solo, preset, gain
  and pan sliders, and an **Edit** button. Reset and "Copy sound to all voices" move into the pane.
- **The pane** is an `<aside aria-label="Sound editor">` beside `<main>`, a fixed width of about 24rem, closed by default.
  It has a tab per voice (in the voice's color, `role="tablist"`) and an **Effects** tab. The roll keeps its size rules in
  the narrower space. Below a breakpoint (about 1000px) the pane stacks under the roll.
- **Modules.** A voice tab shows its preset menu and one collapsible module per group of the table, in the table's order,
  each a grid of knobs. Today's groups give the modules Wave (with the waveform preview), Envelopes (the two ADSR editors,
  each with its four knobs) and LFO. Later steps add Oscillator, Filter, Modulation overview, Unison and glide, FM, and
  Output (gain, pan and the effect sends).
- **The Effects tab** takes the reverb's settings out of the header's `<details>`. The "Church" switch stays in the header
  as a shortcut. S.4 adds chorus and delay here.
- **Group labels and order come from Rust.** `cargo xtask codegen` writes the groups (`PARAM_GROUPS`: key, label, order),
  so a new group needs no hand-written TypeScript (`groupName` in `timbre/panel.ts` goes away).

**The knob.** One control, used for every continuous setting in the pane.

- An element with `role="slider"`, `tabindex="0"`, `aria-valuemin`/`aria-valuemax`/`aria-valuenow` and an
  `aria-valuetext` from `formatValue`, and an `aria-label` that names the module ("Cutoff (filter)"). Built through
  `dom/ui.utils.ts`; drawn with a CSS `conic-gradient` driven by custom properties (`--value`, and in S.3 `--mod-low` and
  `--mod-high`). No canvas, no dependency.
- **Pointer:** a vertical drag with pointer capture, 200 px for the whole range, Shift for a tenth of the speed.
  **Keyboard:** arrows step 1 % of the travel (Shift: 0.1 %), Page Up and Page Down 10 %, Home and End the ends.
  **Double-click** resets to the default. **Enter**, or a click on the value under the knob, opens a number field for an
  exact value, clamped into range.
- It moves along the setting's scale with today's `toSlider`/`fromSlider` (logarithmic times and rates included).
- The rules (drag and key to value, the arc angles) are pure functions with seeded property tests (`web/src/testing/
  seeded.ts`); the element is a thin shell.

**Code.**

- `web/src/editor/`: the pane (tabs, open and close, which voice), the modules, the knob and its pure model, each with
  tests. The pane builds from the generated table, so a setting added in Rust appears in its module without page code.
- `web/src/timbre/`: `panel.ts` becomes the mixer strips; `model.ts`, `adsr.ts` and `canvas.ts` stay (the state, the
  coalescer and storage are unchanged, so stored settings survive).
- `web/src/reverb/control.ts` builds its controls in the Effects tab.
- Which tab is open and whether the pane is shown are kept in memory only; the sound itself is already in storage and in
  the download link.

### Acceptance

- [x] Knob properties (seeded): position ↔ value round-trips on every scale; dragging and keys are monotone and clamp at the
      ends; Shift is finer; the arc angle is monotone in the value.
- [x] Playwright: Edit opens the pane on that voice; a knob moved by keyboard changes the value, the synth receives it (the
      download link changes) and it survives a reload; the reverb works from the Effects tab; the pane stacks on a narrow
      viewport; mute and solo on the strips still silence and restore (the existing tests, moved).
- [x] No sound changes: golden audio unchanged; html-validate, stylelint and oxlint pass with no new exceptions.

**Done as built** (departures from the sketch above): the pane's modules are one per group, so the two ADSR editors are the
"Wavetable envelope" and "Loudness envelope" modules rather than one "Envelopes" module; `Group::ALL` fixes their order in
Rust. The Output group (gain, pan) stays on the mixer strips until S.3 and S.4 add the sends to an Output module. The
pane is opened by Edit on a strip, and the strips are still shown by the header's Voices button. The knob's pure rules are
in `web/src/editor/knob-model.ts`; `copySound` joined `timbre/model.ts` so the page's "Copy sound to all voices" has a
tested rule. Verified under WSL2: `cargo xtask check` for fmt, clippy, test, wasm, codegen, spell, arch, html, css, web and
e2e (66 of 66 Playwright tests).

## Exponential envelopes and choice settings (piano-voice V.3)

Piano-voice [V.3](../piano-voice.md#v3-exponential-envelopes) is done here, second, because the filter envelope of S.1 sounds
wrong without it. Its acceptance items are in its own plan. This track adds what the editor needs for it:

- **Choice and integer settings.** `Scale` gains `Integer` and `Choice` (a list of labels). The value is still an `f32` in
  the C ABI, and `Patch::with` refuses a value that is not a whole number in range. Codegen writes the labels, so the page
  shows a choice as a segmented control (or a select, when there are many) and never hard-codes its labels.
- `amp_curve` and `morph_curve` (Linear, the default, or Exponential) are the first choice settings; each ADSR editor in
  the pane gets a Lin/Exp switch and draws the curve it plays.

### Acceptance

- [x] Properties: a choice or integer setting refuses non-whole and out-of-range values; codegen writes every label.
- [x] Playwright: switching a curve changes the drawing and the download link.

**Done as built:** `Scale` gained `Integer` and `Choice(&[&str])` and `ParamSpec::accepts` (finite, in range, whole where the
scale says so); codegen writes `labels` for every setting (empty unless a choice). The choice is the segmented control in
`web/src/editor/choice.ts`; the page draws the curve with `stagePoints` (`timbre/adsr.ts`). `ABI_VERSION` is 6. Verified
under WSL2: fmt, clippy, test, codegen, spell, arch, wasm (73 KB), web and e2e (67 of 67).

## S.1 Resonant filter

A zero-delay-feedback state-variable filter (Zavalishin, *The Art of VA Filter Design*, ch. 4; the same structure as Simper's
trapezoidal SVF): low-pass, band-pass and high-pass from one structure, stable under fast modulation. One filter per voice,
after the oscillator.

**Settings** (group Filter):

| Key | Range | Default | Notes |
|---|---|---|---|
| `filter_mode` | Off, Low-pass, Band-pass, High-pass | Off | Off skips the filter: today's sound bit for bit |
| `filter_cutoff` | 20 Hz – 20 kHz, logarithmic | 20 kHz | Smoothed like the wavetable position |
| `filter_resonance` | 0 – 1 | 0 | Mapped to the damping so that 1 stays just short of self-oscillation |
| `filter_key_track` | 0 – 1 | 0 | 1: the cutoff follows the note's frequency, relative to middle C |
| `filter_velocity` | −4 – 4 octaves | 0 | Velocity 1 moves the cutoff by this much (piano V.5's brightness) |
| `filter_attack`, `_decay`, `_sustain`, `_release`, `_curve` | as the other envelopes | | Its own ADSR |
| `filter_env_depth` | −8 – 8 octaves | 0 | Signed: a negative depth closes the filter as the envelope rises |

- **The cutoff is summed in octaves** (base, key tracking, velocity, envelope, and from S.3 the modulation slots) and
  converted to frequency once per sample, then clamped to [20 Hz, 0.45 × sample rate]. The coefficient (a tangent) is either
  computed per sample with a rational approximation or every 16 samples and interpolated; the step measures both and keeps
  the cheaper one that passes the properties.
- Key tracking uses the frequency the synth receives, not a MIDI number, so it respects every temperament
  (plans/archive/player.md, P.11).
- **In the editor:** a Filter module with the mode as a segmented control, four knobs, the filter's ADSR editor with its depth
  knob, and a drawing of the magnitude response at the current settings. The response is computed in Rust (a new export,
  `synth_filter_response`, like `synth_wave_preview`), because the page holds no audio logic.
- A 4-pole ladder is a possible second character later, as a fifth mode.

### Acceptance

- [x] Properties: `filter_mode` Off is today's output bit for bit; the low-pass response at DC is 1 and the high-pass's is 0
      at every resonance; for random cutoff and resonance sequences changing every sample, the output stays bounded and
      finite (stable at any rate of change); cutoff changes are smoothed (no step larger than the smoothing allows).
- [x] The drawn response matches the measured response of the rendered filter within 0.5 dB.
- [x] Render cost recorded; golden audio unchanged.

**Done as built:**

- **Settings** are the table above, numbers 16 to 26 (`filter_mode` 16 … `filter_env_depth` 26); `filter_resonance` maps to
  the damping k = √2·(1 − r) + 0.04, so 1 is a quality factor of 25, short of self-oscillation. `ABI_VERSION` is 7.
- **Coefficients are computed per sample** with a tangent and a power of two (not every 16 samples): the cost is small enough
  (below) that the interpolation was not worth its extra state. The cutoff and resonance glide through the voice's `Live`
  state.
- **Render cost** (native release, `examples/render_budget.rs`, 24 voices and the church reverb): 45.9 µs a block without the
  filter, 72.8 µs with a resonant low-pass and its envelope on every voice, 2.7 % of the 2,667 µs budget. The WASM module grew
  from 73 KB to 114 KB (the libm functions the filter links), within the 200 KiB budget.
- **Code layout:** `filter.rs` (the SVF and the analytic response), `patch/access.rs` (reading and writing a setting by its
  number, with one id-to-field mapping), `voice_config.rs` (`VoiceConfig` moved out of `voice.rs`, which reached its line cap).
  `Group::Filter` comes after Wave in the editor. The editor's Filter module is the generic group module: the mode as a
  segmented control, the knobs, the filter's ADSR editor with its Lin/Exp switch, and the drawn response.
- Verified under WSL2: fmt, clippy, test, spell, arch, wasm, codegen, web and e2e (68 of 68).

## S.2 Pulse, PWM and unison

**Pulse.** A pulse of width w is the saw minus a copy of itself shifted by w, read from the same band-limited saw table, so
it obeys both Nyquist limits for every width. Its DC offset is removed and it is scaled so that its peak never exceeds the
square's.

- `pulse_width`, 0.05 – 0.95, default 0.5. The square position of the morph (2) plays the pulse: at exactly 0.5 the square
  table itself is read (today's sound bit for bit); any other width reads the saw twice. At 0.5 the two agree within float
  rounding (with the same kernel they hold the same odd harmonics), so modulating the width through 0.5 does not step.

**Unison.** Up to seven copies of the note inside **one pool voice** (a fixed array of phases), so unison never steals other
notes.

| Key | Range | Default | Notes |
|---|---|---|---|
| `unison` | 1 – 7, integer | 1 | 1 is today's mono path, bit for bit |
| `unison_detune` | 0 – 50 cents | 10 | Copies evenly spaced in cents from −d to +d; with an odd count one copy is exact |
| `unison_spread` | 0 – 1 | 0.5 | Copies placed evenly across ± spread around the patch's pan |

- Copies start at fixed, spread phases (golden-ratio steps), so the start is the same on every render without needing the
  noise generator, and they do not start in phase.
- The sum is scaled by 1/√N, so the loudness of uncorrelated copies stays about the same as N changes.
- **A voice with more than one copy renders in stereo.** Each copy is placed at the patch's pan plus its spread offset, by
  the same constant-power law. The voice's two channels are filtered by two filter states that share one set of
  coefficients. With one copy the voice stays on today's mono path.
- **The band limit:** the table is chosen for the highest copy's frequency, so detune never pushes a harmonic past Nyquist
  (S.3 generalizes this).
- **In the editor:** an Oscillator module (wavetable, pulse width, the waveform preview showing the pulse) and a Unison
  module.

### Acceptance

- [x] Properties: the pulse at width ½ equals the square table within 1e-6; both Nyquist limits hold for every width, kernel
      and detune; `unison` = 1 is today's output bit for bit; a spread of 0 puts every copy at the patch's pan; the stereo
      voice at spread 0 and the mono voice give the same left and right within rounding.
- [x] `examples/render_budget.rs` gains the worst-case scenario of decision 9; the result is recorded here, and the maximum
      copies is lowered if it is over budget.

**Done as built:**

- **Settings:** `pulse_width` (27, in the Wave group), and the new Unison group: `unison` (28, an integer, 1 to 7),
  `unison_detune` (29, cents) and `unison_spread` (30). `ABI_VERSION` is 8 (`synth_wave_preview` gains the pulse width).
- **The pulse** is `κ·(saw(φ) − saw(φ + w)) / (2·max(w, 1 − w))`, with κ read off the tables at a quarter cycle so it holds for
  every kernel. Below tables of about 16 harmonics a narrow pulse's ripple is a larger share of its height than the square's
  (twice the edges), so the peak property is tested from there up; the equality with the square at ½ holds at every table.
- **Unison** is `unison.rs` (`Bank`): the count is read at note start, detune and spread glide. Placement is a balance around
  the patch's pan, not a pan offset (decision of the build: (1, 1) at the middle, so a spread of 0 is the mono sound, and the
  patch's smoothed gains stay the one place a voice is panned). Every voice now renders into two scratch buffers; a voice with
  one copy writes the same sample to both. The filter has a second state for a voice with copies.
- **The alias test** takes a list of pitches (every peak must be a harmonic of some copy) and covers pulses of six widths at
  three pitches, unisons at 50 cents, and an 11.9 kHz saw whose second harmonic of the highest copy would pass Nyquist unless
  the table is chosen for that copy (checked: the test fails if the choice is removed).
- **Render cost** (native release, 24 voices and the church reverb): 67.7 µs a block with no new feature (it was 45.9 µs
  before the two scratch buffers: about 1.5 times, for 2.5 % of the budget), 101.1 µs with the filter, and **272.4 µs, 10.2 %
  of the budget, with seven copies, a pulse, the filter and its envelope on every voice**. WASM runs a few times slower than
  native, so the worst case is expected to stay under decision 9's 50 %; the maximum stays at seven copies. The WASM module is
  120 KB of its 200 KiB.
- **Editor:** the Wave module draws the pulse; the Unison module has the copies as a whole-number knob (arrows step by one),
  detune and spread. Golden audio is unchanged.

## S.3 Noise and modulation slots

**Noise.** A small generator of our own in `mt-synth` (for example xoshiro128\*\*, Blackman & Vigna 2018), seeded per note
by a SplitMix-style mix of `SynthConfig::seed`, the note's key and its start frame (decision 7). `noise`, 0 – 1, default 0,
mixes white noise with the oscillator before the filter, which colors it.

**Sources and targets.** The routing is fixed-size; each source is computed once per sample and each target is a sum.

| Sources | Range | | Targets | Full scale of amount ±1 |
|---|---|---|---|---|
| Loudness envelope | 0 – 1 | | Pitch | ±24 semitones |
| Wavetable envelope | 0 – 1 | | Wavetable | ±3 positions |
| Filter envelope | 0 – 1 | | Pulse width | ±0.45 |
| LFO 1 (today's LFO) | −1 – 1 | | Cutoff | ±8 octaves |
| LFO 2 (new) | −1 – 1 | | Resonance | ±1 |
| Velocity | 0 – 1 | | Noise | ±1 |
| Key: octaves from middle C, ÷ 4 | −1 – 1 | | Level | ±1 (a factor, clamped 0 – 1) |
| Random, per note | −1 – 1 | | Pan | ±2 (clamped −1 – 1) |

The sources and targets are tables in Rust like the settings, written by codegen with their labels and units, so the page
shows "+35 ct" or "−1.2 oct" and never hard-codes a list. S.5 appends FM index as a target.

**Settings.**

- `lfo_shape` for LFO 1 (Sine, the default, Triangle, Square, Saw, Sample and hold); `lfo2_rate`, `lfo2_shape` and
  `lfo2_fade` (a fade-in time, for delayed vibrato). Sample and hold draws from the note's generator.
- Six slots: `mod1_source` … `mod6_source` (a choice: None or a source), `mod1_amount` … (−1 – 1) and `mod1_target` … (a
  choice). Amounts use a new `Scale::Bipolar` (signed square), so small amounts such as vibrato get most of the knob's travel.
- The routes that exist today stay where they are and keep their numbers: the wavetable envelope's depth, LFO 1's depth on
  the wavetable, and S.1's filter envelope depth. The overview shows them as built-in routes.

**Behavior.**

- A slot whose source is None or whose amount is 0 is skipped, so it changes nothing, bit for bit.
- Amounts glide like the other settings. When a slot's source or target changes while notes sound, its amount ramps to 0,
  the routing switches, and it ramps back, over the smoothing time, so a change never clicks.
- Every target is clamped into its range after the sum.

**The band limit follows the pitch.** A pitch target, glide and drift move a note's frequency while it sounds. Once per
segment (at most 128 frames) the voice bounds the highest frequency it can reach in the segment (its frequency, the largest
upward pitch offset, the highest unison copy), picks the table for that bound, and crossfades to it when it changes, reading
both tables as the kernel switch already does. A small margin keeps a vibrato from switching tables every segment.

**In the editor (decision 4).**

```text
FILTER   [Off|LP|BP|HP]
  Cutoff  (o) 1.2 kHz  [+]          ← the ring shows the range the routes sweep
     ← Filter env   −0.30  (o) [×]
     ← Velocity     +0.25  (o) [×]
  Resonance (o) 0.40   [+]

LFO 2  Rate (o) 0.3 Hz  Shape [Tri v]  Fade (o)        → 1    ← badge: hover lights up its targets

MODULATION   4 of 6 slots used
            Pitch Wave PW Cut Res Noise Level Pan
  Amp env     .     .   .   .   .    .     ■    .      ← built-in routes shown muted
  Filter env  .     .   .   ▓   .    .     .    .
  LFO 1       ░     ▒   .   .   .    .     .    .
  LFO 2       .     .   ▓   .   .    .     .    .
  Velocity    .     .   .   ▒   .    .     .    .
```

- Every control that is a target gets a `+` that offers the sources (a select); a route row has a small amount knob and a
  remove button. When all six slots are used, `+` is disabled and says why.
- Targets without a knob of their own have a row in their module: Pitch in Oscillator, Level in Envelopes, Pan in Output.
- The knob's ring shows the sweep of its routes at their current amounts (`--mod-low`, `--mod-high`), computed from the
  ranges in the generated table, not from the live signal.
- Source modules (the envelopes, LFO 1, LFO 2 and a "Per note" module for velocity, key and random) carry a badge with the
  number of their routes; hovering or focusing the badge highlights the target knobs, the route rows and the grid's row.
- The overview grid has a cell per source and target, shaded by signed amount (a diverging scale, legible in both color
  schemes), with an `aria-label` per cell; clicking a cell scrolls to the route and focuses its knob.
- The pure rules (which slot a new route takes, the ring's range, the grid's cells) are functions with tests; the slots in
  the patch table are the only state.

### Acceptance

- [x] Properties: rendering is identical for the same seed and differs between seeds; noise does not depend on the pool
      voice a note lands in (the same score with a smaller pool steals differently and gives the same noise per note); a slot
      with amount 0 or source None changes nothing; targets stay in range for any amounts; a routing change never steps.
- [x] The alias-spectrum test holds with pitch modulation at full scale and with vibrato, at every pitch; the table
      crossfade is click-free.
- [x] Playwright: adding a route from a target's `+` fills a slot, shows on the grid and in the download link; removing it
      frees the slot; the badge highlights its targets.

**Done as built:**

- **Settings** (numbers 31 to 53): `noise` (Wave group), `lfo_shape`, `lfo2_rate`, `lfo2_shape`, `lfo2_fade` (the new LFO 2
  group), and the slots `mod1_source` … `mod6_target` (the Modulation group). `Scale::Bipolar` is the new scale. `ABI_VERSION`
  is 9. `SOURCES` and `TARGETS` (labels, ranges, full scales, the setting each target moves) are tables in Rust that codegen
  writes.
- **The noise seed uses the note's key only, not its start frame** (a departure from decision 7): the frame a host
  schedules a note at counts from whenever it started (the page after a seek or a clear), the WAV's from zero, so mixing it in
  would make the download differ from the page. A key is a note's place in the roll and is the same in both.
- **Where the code is:** `noise.rs`, `lfo.rs`, `modulation.rs` (the enums and tables), `router.rs` (the slots at work),
  `movers.rs` (a voice's LFOs, noise and routing), `band.rs` (the table follows the pitch), `finish.rs`, `live.rs`,
  `note.rs`, and `patch/table.rs` (the table of settings, apart from the types in `patch/params.rs`).
- **The built-in routes stay as they were:** LFO 1's depth on the wavetable, the wavetable envelope's depth, and the filter
  envelope's depth. The overview grid shows slots only, not those three (a departure from the sketch).
- **Editor:** each knob a source can move (wavetable, pulse width, cutoff, resonance, noise) has a `+` select under it and a
  row per route (amount knob, the sweep in the target's units, a remove button); its ring shows the sweep. The pitch, level and
  pan, which have no knob, are added from the Modulation module, which also holds the overview grid, the slot count, and the
  per-note sources (velocity, key, random). Envelope and LFO modules carry a badge ("→ n"); hovering or focusing it
  highlights its routes, targets and grid row. The tab is rebuilt when a route is added or removed, not when an amount moves.
- **Render cost** (native release, 24 voices and the church reverb): about 92 µs a block with no feature in use (3.5 % of the
  budget; the LFO 2, the router and the table bookkeeping run every sample), 199 µs with the filter,
  **362 µs (13.6 %) with seven copies, a pulse, the filter and its envelope on every voice**. The route loop is skipped when no
  slot is routed. WASM runs a few times slower than native, so the worst case is expected near but under decision 9's 50 %; it
  is not measured in WASM, and the next steps re-run `examples/render_budget.rs`. The WASM module is 132 KB of its 200 KiB.

## S.4 Chorus and tempo-synced delay

**The chain (decision 3).** Each patch gets `chorus_send` and `delay_send` (0 – 1, default 0), taken after its gain and pan.
The voices fill three stereo buses: dry, chorus send and delay send. The chorus and the delay return into the dry mix, then
master gain → reverb → limiter. A unit whose send bus has been silent for longer than its tail is skipped, so with every send
at 0 the output is today's, bit for bit.

**Chorus**, in the style of the Juno-60's: two short delays (about 1.5 – 5 ms) swept by one triangle LFO, in opposite phase
left and right, read with 4-point Hermite interpolation. Settings: rate, depth and level, plus Juno-like presets (I, II).

**Delay**, stereo with optional ping-pong:

| Key | Range | Default |
|---|---|---|
| `delay_note` | a choice: 1/32 … 1/2, with dotted and triplet values | dotted 1/8 |
| `delay_feedback` | 0 – 0.95 | 0.35 |
| `delay_tone` | a low-pass in the feedback loop, 500 Hz – 20 kHz | 6 kHz |
| `delay_ping_pong` | Off, On | Off |
| `delay_level` | 0 – 1 | 0.5 |

- Chorus and delay settings form an effects table like the reverb's (`EFFECT_PARAMS`), set through a new export
  `synth_set_effect`; the reverb stays on its own table.
- **Tempo events (decision 2).** `EventKind::Tempo { seconds_per_quarter }` joins the queue, scheduled by a new export
  `synth_schedule_tempo(handle, seconds, seconds_per_quarter)`. Before the first event the tempo is 120 quarters a minute.
  The delay time is the note value times the seconds per quarter, clamped to the delay memory (4 s per channel, allocated in
  `Synth::new`).
- **Hosts.** The performance the page fetches gains its tempo segments, in seconds, already scaled by the page's tempo
  (a wire type through `cargo xtask codegen`); the transport schedules a tempo event at each one. `mt-playback`'s WAV render
  schedules the same events from the same `TempoMap`, so the download's echoes land where the page's do.
- **No clicks.** A new delay time is reached by moving the read position at a bounded rate (a tape-like pitch bend), never by
  a jump.
- **In the editor:** the Effects tab gets Chorus and Delay sections next to Reverb; the delay shows its current time in ms.
  Each voice's Output module gets the two send knobs.
- **The download.** The `sound=` document gains an `effects` section; its version goes to 2, and
  `crates/mt-server/src/routes/sound.rs` reads both versions.

### Acceptance

- [x] Properties: with every send at 0 the output is unchanged bit for bit; with feedback below 1 the delay's impulse response
      always decays; a tempo event never makes a step in the output (bounded slope); muting a voice silences its sends.
- [x] A rendered test: echoes of a click land at the note value's time at two different tempos, within one sample.
- [x] Playwright: a delay send on one voice changes the download link; changing the page's tempo moves the echoes (the
      WAV the link points at changes length).
- [x] docs/synth.md's chain, the tempo event and the effects table are updated.

**Done as built** (departures from the sketch above): the two send sliders sit on each voice's mixer strip beside gain and pan,
not in an Output module (the pane has none yet; `copySound` keeps a voice's own mixer settings, sends included). The delay
shows its note value in a menu, not its time in ms (the time depends on the tempo, which only the synth knows). The Juno
presets I and II are not built; the chorus has rate, depth and level. A document without effects stays version 1, so links
made before this step keep their text; only one with `effects` is version 2. The player sends the tempo in force at the
playhead at once and later tempos as they come into its four-second window. `mt-playback` runs the render on past the music
for the echoes (at most ten seconds). Verified under WSL2 (fmt, clippy, test, arch, deny, meta, spell, codegen) and natively
for wasm, web and e2e (75 of 75 Playwright tests); `tombi` and `rumdl` are not installed here, so the toml and docs checks
did not run.

## S.4b Generic modulators

**Why.** After S.3 the sound was half generic and half wired in: any LFO or envelope could feed any target, but the loudness
and wavetable envelopes, LFO 1's depth on the wavetable and the filter envelope were fixed routes with their own settings, so
a source's share of a target could not always be tuned. The owner asked for one kind of source: no semantic difference
between the amplitude envelope and any other, LFOs and envelopes added with a button, and by default one ordinary envelope
routed to the output level and the wavetable position, customizable.

**Decisions (taken with the owner, 2026-12-05).** Capacity 4 envelopes, 4 LFOs and 16 slots. A voice sounds until every
envelope routed to the level has finished its release; with none routed, a note-off fades it out in 5 ms.

- **The model.** `VoiceConfig` holds `envelopes: [EgConfig; 4]` and a like array of four `LfoSetting`s, each with an `on`
  switch (an off one is 0 and costs nothing), the sixteen `slots`, and the plain settings `morph`, `level`, `noise`,
  `pulse_width`, `filter` and `unison`. Gone: the loudness and wavetable envelopes, `morph_depth`, `lfo_depth`, the filter's
  envelope and its depth, and `lfo2`. `Source` is None, `Eg1`–`Eg4`, `Lfo1`–`Lfo4`, velocity, key, random.
- **The level is a target like the rest.** The output level is `level` (default 0) plus what the slots add, clamped to 0 – 1,
  times the velocity. The default patch routes envelope 1 to Level (amount 1) and to Wavetable (amount 0.2).
- **What ends a voice** (`movers.rs`, `fades.rs`): the envelopes with a route to the level that are on; a stolen voice fades
  out over its patch's steal fade and its new note's envelopes start from zero. An envelope switched on while a note is held
  starts at once; one switched off stops.
- **In the editor.** Envelope and LFO modules exist only while on; "+ envelope" and "+ LFO" take the first one that is off,
  and a module's × switches it off and removes the routes from it. A route's source menu offers only what exists. Sources
  carry the setting that switches them on (`SourceInfo::switch`), so the page hard-codes no list.
- **The numbers changed.** The settings were renumbered (104 of them), `ABI_VERSION` is 11, and presets and the golden audio
  were rewritten: the default sound now moves its wavetable position with the one envelope. Sounds saved by the page under
  the earlier layout are ignored (the storage key is `mt.timbre2`), and `sound=` links made before this step are not
  supported: the format stays version 2, but the setting names and the `mod` source numbers changed, so an old link is
  refused for a name that is gone or, for the `mod` settings, read with other meanings. Not done: a version 3 that refuses
  them outright.
- **Known edges.** A route from an envelope to the level added while a note is already releasing ends the note at once
  (the envelope never started); an LFO switched on while a note is held starts at its phase 0 with no fade-in. An
  envelope switched off while a note sounds releases instead of stopping, so removing it does not click.

### Acceptance

- [x] Properties: an envelope routed to the level ends the voice when it finishes; the longest of several does; with none
      routed a note-off gates the voice out in 5 ms; a level of 0 with no route is silent; an envelope switched on or off
      while a note is held starts or stops it; amounts are shares (a fifth of an envelope moves a target a fifth as far).
- [x] Playwright: the default routes show; "+ LFO" adds a module that a route can use; "+ envelope" adds up to four, each
      removable with its routes; sixteen slots, the seventeenth refused.
- [x] docs/synth.md describes the model and what keeps a voice sounding.

**Done as built:** `render_budget` (native release, 24 voices and the church reverb): 128 µs a block with nothing special
(4.8 %, was 3.5 %, because every voice now runs the routes every sample), 241 µs with the filter and an envelope on its
cutoff (9.0 %), **403 µs (15.1 %)** in the worst case; WASM is 153 KB of its 200 KiB. The golden audio
(`tests/fixtures/audio/chord_progression.f32`) was regenerated because the default sound changed.

## S.5 Two-operator FM

A sine modulating a sine (phase modulation, as in Chowning 1973 and the DX7), mixed with the wavetable oscillator.

| Key | Range | Default | Notes |
|---|---|---|---|
| `fm_level` | 0 – 1 | 0 | The FM pair's share of the oscillator; 0 skips it |
| `fm_ratio` | 0.25 – 16, logarithmic | 1 | Integer ratios are harmonic; others give bells and metallic tones |
| `fm_index` | 0 – 10 | 2 | The peak phase deviation in radians |

- The index's envelope is a modulation route: FM index is appended as a target, so any envelope can drive it (presets use
  the loudness or the filter envelope).
- **Carson's rule.** The highest strong partial lies near the carrier frequency plus (index + 1) × the modulator frequency.
  Per segment, the total index is capped so that this stays below Nyquist at the highest frequency the voice can reach
  (S.3). Low notes keep their full index; high notes lose brightness rather than alias.
- **In the editor:** an FM module (level, ratio, index) with the index's routes under it.

### Acceptance

- [x] Properties: index 0 at `fm_level` 1 is a sine; `fm_level` 0 is today's output bit for bit (the golden audio is
      unchanged); the cap holds for every ratio and index (a property test on `capped_index`).
- [x] The alias-spectrum test holds at every pitch, ratio and index: nine cases from 220 Hz to 11 kHz, ratios ¼ to 3½,
      indices to 10, under every kernel. With the cap switched off the same test fails (−30 dB at 1 kHz), so it bites.

**Done as built:** `fm.rs`, settings 104 to 106 (`fm_level`, `fm_ratio`, `fm_index`, the new FM group; appended, so no number
moved), FM index as target 8 (full scale 10), `ABI_VERSION` 12. The FM pair is mono per voice (not per unison copy) and is
crossfaded in before the noise and the filter. The cap uses a sideband reach of `index + 5·∛index + 2` multiples of the
modulator instead of Carson's `index + 1`, because Carson's rule holds about 98 % of the power and the alias test asks for
−80 dB; it is applied every fourth sample with the pitch, not once a segment, so a pitch route is followed. The page needed
no new code: the FM module and the `+` under the index come from the generated tables. `render_budget` (native release):
FM and a routed index on every voice 301 µs a block (11.3 %); everything on at once now **647 µs (24.3 %)**, not yet
measured in WASM, which runs a few times slower, so decision 9's 50 % needs that measurement before S.9.

## S.6 Sync and designed tables

Families of tables, built with the inverse-FFT builder of piano-voice
[V.4](../piano-voice.md#v4-tables-from-any-spectrum-by-inverse-fft) and swept by the morph, so the wavetable position, its
envelope, LFO 1 and the slots all move through a family.

- `wave_family`: Classic (sine, triangle, square, saw; the default), Sync, Formant, Tilt. The morph's range 0 – 3 is spread
  over the family's tables.
- **Sync**: the waveform of a saw (or sine) reset at every cycle of the master, at ratios 1 to 8; its Fourier series is in
  closed form. Sync tables keep their own phases (V.4 as built takes amplitudes only, a sine series, so S.6 extends
  `wavetable/synthesis.rs` to take a phase with each amplitude), because the tearing edge is the sound; the
  ratios are spaced so that crossfading neighbors stays within a stated tolerance of the exact table in between.
- **Formant**: harmonics weighted by humps fixed in harmonic number (a vowel-like color that moves with the pitch; fixed in
  hertz is the instruments track's filter bank). **Tilt**: spectra from −12 to −2 dB per octave (departure: the plan said
  +3, which the linear-interpolated tables cannot keep below the alias test's −80 dB).
- **Budgets**: the table memory and startup build time of each family are measured and agreed with the owner; families are
  built in the background like the kernel switch.

### Acceptance

- [x] Properties: both Nyquist limits hold for every table of every family under the two kernels at the ends of the
      taper (Dirichlet, Gaussian); `wave_family` Classic is today's output bit for bit (the golden audio, with the pulse,
      is unchanged: it caught a bug in the first version of the family read); the sync series equals a Gauss–Legendre
      quadrature of the synced cycle within 1e-6 (not a brute-force DFT, whose resolution is the weaker check).
- [x] The alias-spectrum test holds for every family at 40 Hz, 5 kHz and 11 kHz and at two positions (1.3, 3.0).
- [x] The budgets are measured, agreed and recorded (below). Agreed: the owner chose a fixed 4,096 length, built on demand.

**Done as built:** `wavetable/families.rs`, setting 110 (`wave_family`, appended; the Wave module has a Family choice),
`ABI_VERSION` 15 (`synth_wave_preview` takes the family first). Departures: (1) frames are stored as extra frames of
`Wavetables`, built by the same builder after the classic shapes, and **allocated the first time a patch asks for them**
(`Synth::set_patch`), the one control-plane allocation after `new`; a voice sounds classic until the build is done; (2) the
tilt's top slope is −2 dB per octave; (3) sync frames are 0.5 of a ratio apart (15 frames, 6.9 MB per set) and crossfading two
neighbors stays within 1.1 of the table's peak of the exact table between them (1.02 measured): a hard-synced saw changes its
shape fast with the ratio, so the crossfade is a blend of two sync sounds, not the sound between them; closing it to a quarter
would take 71 frames and 32 MB; (4) the alias test reference is the loudest harmonic, not the fundamental, since sync and tilt
put the energy higher. **Budgets:** nothing is built until a patch selects a family; `synth_new` is 6.3 ms in WASM (6.7 before;
a classic patch is unchanged); the first draw of a family in WASM takes 33 ms (Sync), and the page's preview synth then holds 7
MB more per family; the longest render call during a family's background build is 0.55 ms of the 2.67 ms quantum in WASM (a
review asked); the worst-case render is 23.3 % of the quantum in WASM (24.4 % native), the same as before families. WASM module
173 KB of 200 KiB.

## S.7 Glide and mono mode

| Key | Range | Default |
|---|---|---|
| `voice_mode` | Poly, Mono, Legato | Poly |
| `glide` | 5 ms – 2 s, logarithmic | 80 ms |

- **Poly** is today's behavior. **Mono**: one note at a time per patch; a legato note changes the pitch at once without
  retriggering the envelopes. **Legato**: the same, and a legato note glides to its pitch.
- **Legato is decided per frame (decision 1).** For a mono patch, a note-off only marks its note; after every event of the
  frame is applied, the patch either moves to the newest note still held (legato), or releases. So touching notes are legato
  and a rest retriggers. Among notes starting on the same frame the highest wins.
- A held-note stack per patch (fixed capacity, 8 notes) gives last-note priority: releasing the sounding note returns to the
  most recent note still held.
- The glide is linear in log frequency and takes `glide` seconds whatever the interval (constant time), so it arrives on time.
  The band limit follows it (S.3).
- **In the editor:** Mono and glide sit in the Unison and glide module; the glide knob is disabled unless the mode is Legato.

### Acceptance

- [x] Properties: Poly patches are unchanged bit for bit (the golden audio is unchanged); in Legato the glide reaches the
      target pitch in its time and is monotone (a unit test per interval, and zero crossings of a rendered glide); touching
      notes do not retrigger and a rest does; the stack never loses a held note (a property test against a model) and never
      allocates (the no-allocation test runs a legato patch); a chord in one voice plays its highest note.
- [x] The alias-spectrum test holds for a legato glide up to 11 kHz, 5 kHz and 700 Hz once it has arrived; with the glide
      left out of the band limit it fails (−9 dB). Not done: a chorale rendered with every voice in Legato (the test uses a
      single glide; a chorale has one patch per voice, so no voice can take another's note).

**Done as built:** settings 107 and 108 (`voice_mode`, `glide`; appended, so no number moved; the Unison module is now
"Unison and glide"), `ABI_VERSION` 13. The held-note stack and the settle after each frame are `mono.rs`; the glide is
`glide.rs`, a number of semitones kept in the voice's movers and added to the pitch, so the band limit, the FM carrier and
the unison needed no change but the reach. A legato note keeps the velocity of the note that started the voice, and the
filter's key tracking keeps its pitch (both a choice, to keep the legato sound steady). The editor disables the glide knob
unless the mode is Legato (`inert`, with a test).

**Known edges** (from the review): a legato move to a lower note keeps the wavetable chosen for the note that started the
voice (a duller sound than a fresh note, never aliasing); a held note whose envelope has already finished (a decay-only
patch) starts again from the stack when a newer note is released; if one `NoteKey` is held on two mono patches, or on a poly
voice and a mono stack, a note-off ends only one of them (keys are distinct per note, as the wasm engine documents). A mono
patch leaves a voice alone while another patch's note is stealing it, and holds no note that has no frequency.

## S.8 Analog drift

- `drift`, 0 – 1, default 0: a slow, seeded, bounded wander per voice in pitch (each unison copy its own, up to ±6 cents at 1)
  and cutoff (up to ±⅙ octave at 1). It is the note's generator through a one-pole low-pass of about 0.5 Hz, rescaled so its
  bound holds.

### Acceptance

- [x] Properties: amount 0 is today's output bit for bit (the golden audio is unchanged); the wander stays within its bound
      (40 s of eight seeds); same seed, same wander; copies wander independently.

**Done as built:** `drift.rs`; setting 109 (`drift`, in the Unison and glide module; appended), `ABI_VERSION` 14. The wander is
moved every fourth sample, as the pitch is applied, so each step is at most about 0.16 cents, and its low-pass is 0.5 Hz at
that rate. Its generator is its own (the synth's seed and the note's key, salted), so a note's noise and LFO draws are the
same with drift on or off. The table for a note allows for the drift of its highest copy (a test: 1,300 Hz with a 50-cent
unison and full drift takes the table of the copy 56 cents up). Not done: the cutoff's wander shares no part with a copy's
(it has a channel of its own, as designed), so a one-copy voice drifts in pitch by its one channel.

## S.9 Presets and the check by ear

- **Presets**, designed by ear in the spirit of the classic instruments, not copied from any patch: a string pad (saw unison,
  chorus), a bass (Mono, filter envelope), a lead (pulse with PWM, Legato glide, delay send), a bell (FM), brass (filter
  envelope with a slow attack), and **"Switched-On"**: chorales on a 1970s modular, in the spirit of Wendy Carlos's
  *Switched-On Bach* (1968) and Isao Tomita's Debussy albums (1974). Our corpus has both composers.
- Each preset is a whole patch; every existing preset keeps today's sound because every new setting defaults to off.
- docs/synth.md describes the filter, unison, modulation, noise seeding, the effects and the tempo events.

### Acceptance

- [x] Every preset is inside every range (the existing preset test), and a golden file pins the sound of the new ones (one
      file, `tests/fixtures/audio/presets.f32`: a note of each, 0.3 s, left channel; each is also asserted to sound and to be
      finite).
- [x] Playwright: choosing a preset changes the sound sent to the synth and the download link.
- [x] The worst case and the WASM size are within budget, measured and recorded: the module is 164 KB of its 200 KiB, and
      the worst case (24 voices, seven unison copies and a pulse, the filter with an envelope on its cutoff, FM with a
      routed index, drift, chorus and delay sends, the church reverb) costs **22.8 % of a render quantum in WASM** (measured
      in Node's V8 on the built module, 608 µs a block) and 24.4 % natively, under decision 9's 50 %.
- [x] The owner listens to every preset, in the browser and in the download, and accepts them (2026-12-07, after the
      tuning of [synth-polish P.4](../synth-polish.md#p4-preset-tuning)).

**Done:** six presets after the first six: String pad, Bass, Lead, Bell, Brass and
Switched-On, each a whole patch in `patch/presets.rs`. They were designed from the settings, **not by ear**: this is a first
draft to listen to and change, and the plan's last box is the owner's. A preset is a voice's sound, so the chorus and delay
sends (a part of the mixer strip, with gain and pan) are not in it: the pad wants a chorus send and the lead a delay send, to
taste. The first six presets keep their *names* and their character, but not their exact sound: S.4b gave every voice one
envelope for the level and the wavetable position, so their separate wavetable envelopes became a share of that one.
