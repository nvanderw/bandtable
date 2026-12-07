# Player track: a piano roll that is good to listen with

> **Parent:** [plans/README.md, "Side tracks"](../README.md#phases) · **Index:** [plans/README.md](../README.md)
> **Status:** Done, except the checks by ear (P.7, P.8, P.11, P.13), which wait for the owner · **Last updated:** 2026-11-27

This track carries out the five requests in `FEATURE-REQUESTS.md`, fixes the player bugs found while planning them, and adds
the small features the player was missing. It also carries the owner's later request for selectable summation kernels (P.13).
It is a **side track, not a roadmap phase**: Phase 0's exit criterion is unchanged and still waits for the manual browser check
of 0.12.

## Decisions taken with the owner (2026-11-26)

- A side track next to the roadmap, not new Phase 0 steps.
- Tempo is a **percent scale** of the score's own tempo map, not a BPM override.
- The synth goes **stereo**, so each voice can be panned and the reverb is stereo.
- **Playwright is approved** for end-to-end tests in `web/` (docs/dependencies.md), and the owner asked for property-based
  tests wherever they fit.
- Do every item, the "what else" list included, except CI (needs a remote) and the remaining Mozart and Joplin import failures
  (IR work, which belongs with Phase 1's corpus ingestion).

## How to work through this plan

- One commit per step on `main`, after `cargo fmt --all` and `cargo xtask check` pass
  ([docs/build-and-check.md](../../docs/build-and-check.md)). The commit ticks the step's boxes and updates this status line
  and [plans/README.md](../README.md) ([docs/git-workflow.md](../../docs/git-workflow.md)).
- No dependency is added besides `@playwright/test`.
- Every step that changes what is heard or seen adds end-to-end tests to `web/e2e/` (see "Testing strategy"). Listening by ear
  is still a person's job, and the plan says where.

## Steps

- [x] [P.1 End-to-end harness](#p1-end-to-end-harness)
- [x] [P.2 Crisp drawing](#p2-crisp-drawing) (request 5)
- [x] [P.3 Highlight the sounding notes](#p3-highlight-the-sounding-notes) (request 1)
- [x] [P.4 Transport fixes, streaming scheduling, volume](#p4-transport)
- [x] [P.5 Tempo scale](#p5-tempo-scale) (request 2)
- [x] [P.6 Stereo synth](#p6-stereo-synth)
- [x] [P.7 Per-voice timbre](#p7-per-voice-timbre) (request 3; the check by ear is open)
- [x] [P.8 Church reverb](#p8-church-reverb) (request 4; the check by ear is open)
- [x] [P.9 Score details](#p9-score-details)
- [x] [P.10 Loop, deep links, downloads](#p10-loop-deep-links-downloads)
- [x] [P.11 Historical tunings](#p11-historical-tunings) (the check by ear is open)
- [x] [P.12 Property-based UI exploration](#p12-property-based-ui-exploration)
- [x] [P.13 Summation kernels](#p13-summation-kernels) (the check by ear is open)

P.1 comes first, so that every later step lands with its browser tests. P.6 comes before P.7 (pan is a patch parameter) and P.8
(the reverb is stereo). P.13 needs P.7 (the parameter table, `synth_set_param` and the waveform preview) and otherwise runs at
any time.

---

## Testing strategy

**Three layers**, each testing what only it can see.

| Layer | Tool | What it owns |
|---|---|---|
| Rust unit and property tests | `cargo test`, `mt-proptest` | Every law of the music and DSP code: tempo scaling, tunings, pan law, limiter, reverb stability, patch validation, the query parser |
| Pure TypeScript | Vitest, `testing/seeded.ts` | The page's pure logic: pixel snapping, sounding-note search, scheduling windows, ADSR editor geometry, mute/solo, URL state, loop regions |
| The real page in a real browser | Playwright (`web/e2e/`) | Everything that needs a browser: the AudioWorklet and the real WASM, audio actually coming out, canvas pixels at real device pixel ratios, the controls, downloads, deep links |

### Where Playwright adds what nothing else can

1. **The AudioWorklet path.** The WASM module instantiated inside a real worklet, the `?worker&url` bundle, the secure-context
   requirement. Node tests run the module, but not in a worklet.
2. **Sound comes out.** The page has a level meter (P.4) fed by an `AnalyserNode` after the synth, and it publishes its reading
   as a `data-level` attribute. Tests assert silence before play, sound while playing, silence when everything is muted, and a
   tail after the end with the reverb on.
3. **Sync.** The playhead's position, published as `data-position` on the roll, advances at the rate of the audio clock.
4. **Pixels.** The canvas is read back with `getImageData` at device pixel ratios 1, 1.25, 1.5 and 2. A crisp drawing has no
   antialiased edges: no pixel along a note's horizontal run is a strict blend of its two neighbors.
5. **Controls and state.** Picker, play/stop/rewind, Space, seek by click, tempo, the timbre panel, the reverb checkbox, loop,
   deep links (open a URL, find the state), downloads (the file starts with `MThd` or `RIFF`).
6. **Error paths.** A score that does not import shows the server's message; a missing WASM module is reported.
7. **The attribution rule** (docs/data.md): every score shown has its attribution visible.
8. **Property-based exploration** (P.12): seeded random sequences of UI actions, with invariants checked after every action.

**How it runs.** `cargo xtask e2e` builds `mt-server`, assembles a scores directory from our own CC0 fixtures (plus a generated
long piece and a broken file), starts the server on port 3100, runs `npm run e2e` and stops the server. `cargo xtask check`
runs it last. On Windows, Playwright drives the installed Microsoft Edge (`channel: 'msedge'`, present on every Windows 10 and
11), because Smart App Control blocks freshly downloaded browsers. Elsewhere it uses Playwright's Chromium
(`npx playwright install chromium`). Under WSL2 the server runs in Linux and the browser in Windows; Windows reaches WSL's
`127.0.0.1` through localhost forwarding.

**Property tests, by step.** Each step lists its properties. In short:

- P.2: snapped rectangles tile, share edges, survive integer scrolls, stay within half a pixel; hit testing agrees with
  drawing.
- P.3: `soundingAt` equals a brute-force scan.
- P.4: the scheduling window delivers every note exactly once and in order, whatever the window sizes and seek points.
- P.5: a tempo scale divides every exact second by the scale; the playhead mapping round-trips.
- P.6: constant-power pan; linked limiter.
- P.7: every parameter in the table validates its range; smoothing bounds the step; mute/solo laws.
- P.8: reverb stability and decay for random parameters; orthogonal feedback matrix.
- P.10: URL state round-trips; loop regions normalize.
- P.11: octaves are exactly 2:1 in every tuning; regular temperaments have equal fifths; well temperaments ignore spelling;
  12-TET matches the old formula.
- P.12: random UI action sequences keep the page's invariants.
- P.13: kernel weights are bounded and monotone; both Nyquist invariants hold for every kernel; the incremental build equals
  the eager one; the crossfade is bounded.

---

## P.1 End-to-end harness

- `@playwright/test` 1.65.1 in `web/` (devDependency, exact version), recorded in docs/dependencies.md with the owner's
  approval.
- `web/playwright.config.ts`: base URL `http://localhost:3100`, one worker, Edge on Windows and bundled Chromium elsewhere
  (`MT_E2E_BROWSER` overrides), Chromium flags that allow audio without a gesture.
- `web/e2e/`, its own `tsconfig` for the Node side, linted and formatted like `src/`.
- `xtask/src/e2e/`: `cargo xtask e2e` as described above. It fails with the install command when Playwright or its browser is
  missing, like the other web checks.
- First specs (`smoke.spec.ts`): the page loads; the picker lists the fixtures by composer; the first score's title and
  attribution are shown; play starts audio (the worklet's `currentTime` advances and the playhead moves) and stop stops it;
  Space toggles; rewind goes to 0; previous and next step through pieces; hovering a note describes it; a broken score shows
  its error.

### Acceptance

- [x] `cargo xtask e2e` passes under WSL2 with Edge on Windows, and is the last step of `cargo xtask check`.
- [x] The smoke specs above pass.
- [x] docs/build-and-check.md and docs/testing.md describe the e2e layer; docs/dependencies.md records Playwright.

### Done (2026-11-26)

- The first run in Edge was also the first time the AudioWorklet path (0.10's open check) ran in a browser under test: the
  worklet instantiates the module and the playhead follows it.
- The page publishes `data-score`, `data-position` and `data-state` on `#roll`, and a clock shows position and length.
  `watchProblems` fails a test on any failed request, which found the browser's request for a missing `/favicon.ico`; the page
  now declares an empty icon.
- `cargo xtask e2e` refuses to start when port 3100 is taken, and writes the server's output to `<target>/e2e/server.log`.

## P.2 Crisp drawing

**The problem.** `draw.ts` draws in CSS pixels at fractional positions under a `devicePixelRatio` transform. Note edges are
antialiased, and the blur changes as the view scrolls by fractions of a pixel, so edges shimmer and widths flicker. A note edge
and a barline at the same time are rounded separately. Rows are `height / 88` tall, so rows come out uneven. One-pixel strokes
straddle two device pixels. The canvas is resized and `getComputedStyle` called on every frame.

**The approach: snap every edge once, in device pixels.**

- `Viewport` gains `pixelRatio`; geometry works in device pixels and drawing uses the identity transform.
- The scroll offset is quantized: `originPx = round(originSeconds · pps · ratio)`, and a time's x is
  `round(seconds · pps · ratio) − originPx`. Scrolling then moves every edge by the same whole number of pixels, and no width
  changes.
- Each edge is rounded independently (left = `x(start)`, right = `x(end)`, width = `max(1, right − left)`), so touching notes
  share an edge and a note on a barline starts on the barline's pixel.
- Rows have one integer height, `max(1, floor(heightPx / rows))`.
- Lines are filled rectangles of whole device pixels, never strokes.
- `hitTest` uses the same snapped rectangles.
- The canvas is resized only when its size or the pixel ratio changes; theme colors are read once and on a theme change;
  drawing skips notes outside the view by binary search.

### Acceptance

- [x] Vitest properties: touching notes share an edge; widths ≥ 1; an integer scroll moves every rectangle by exactly that
      much; edges within 0.5 device pixels of exact; rows tile; a note at a measure start has the barline's x; hit testing
      matches the rectangles.
- [x] Playwright: no antialiased note edges at device pixel ratios 1, 1.25, 1.5 and 2, before and after scrolling by a fraction
      of a second.

### Done (2026-11-26)

- `pianoroll/surface.ts` sizes the bitmap from a `ResizeObserver` on the device-pixel content box and resizes only when that
  changes. A browser test found that under Playwright's emulated pixel ratio the device-pixel box is reported in CSS pixels,
  which would have halved the bitmap and let the browser upscale it: the box is now used only when it agrees with the CSS size
  times the ratio (`exactSize`, unit tested), else that product rounded. A second browser test checks that the bitmap matches
  the canvas's device size at every ratio, because reading the bitmap back cannot see an upscale.
- The canvas is exactly the ruler plus a whole number of rows tall, so there is no blank remainder at the bottom.
- The pixel test counts pixels that are a strict premultiplied blend of their neighbors, along rows and columns. A control
  case (a rectangle drawn half a pixel off) shows that it finds them.
- Drawing finds the visible notes by binary search (`candidateRange`, property-tested against a scan), and the theme's colors
  are read once and on a theme change.

## P.3 Highlight the sounding notes

- `soundingAt(notes, maxDuration, t)`: indices with `start ≤ t < end`, by binary search. `t` is the latency-corrected playhead,
  so the highlight follows what is heard.
- Sounding notes are drawn opaque (the others are translucent by velocity), with an outline in `--playing`. While stopped, the
  notes under the playhead are highlighted the same way.
- A keyboard strip at the left edge draws the pitch axis's keys; a sounding key lights in its voice's color (a unison splits
  the key between colors).
- A visually hidden live region names what is sounding ("Soprano G4, Alto D4, …") for screen readers. The e2e tests read it
  too.

### Acceptance

- [x] Property: `soundingAt` equals a brute-force scan, including `t = start` and `t = end`.
- [x] Playwright: while playing, the sounding set changes over time and matches the notes under the playhead; after a seek
      while stopped, it names the notes under the new position.

### Done (2026-11-26)

- A lighter tint was tried first and dropped after a screenshot: it made the playing note paler than the others. Sounding notes
  are opaque with an outline instead.
- The live region names each sounding note's part and MIDI number until P.9 brings spelled pitch to the page.
- The note area is right of the keyboard, so pointer positions are measured from the note area's corner (`notePoint`), and the
  hover no longer reports notes under the ruler.

## P.4 Transport

- **Seek while playing**: a click on the roll jumps there and keeps playing (today it is ignored).
- **Ring out at the end**: the natural end of the piece releases the notes instead of clearing the synth, so release tails (and
  P.8's reverb) are heard.
- **Streaming scheduling**: the worklet keeps the piece and schedules a window (4 s) ahead of the render position, refilling as
  it goes. The queue's capacity (4,096 notes) no longer limits a piece's length, and a refused note is reported to the page and
  shown. The window logic is a pure, tested module (`audio/schedule.ts`).
- **Master volume** (a slider; a `GainNode` before the destination) and a **level meter** (an `AnalyserNode`, drawn as a small
  bar, with `data-level` for tests).

### Acceptance

- [x] Property: for any notes, any window sizes and any seek points, the windows deliver every note that ends after the start
      point exactly once, in start order, and never one that has ended.
- [x] Playwright: the meter shows sound while playing and silence after stop; a click while playing moves the playhead and
      playback continues; a generated piece of 6,000 notes plays its last bar; volume 0 is silent.

### Done (2026-11-26)

- `audio/schedule.ts` (`Schedule`) hands out the notes due within a window; `audio/player.ts` (`Player`, no browser API) feeds
  the synth a 4-second window before each render quantum. The worklet owns a `Player`; `SynthEngine` is now only the C ABI
  (`schedule`, `stop`, `render`). A refused note is reported to the page as it happens, and the page says so in the status
  line.
- Properties: the schedule delivers every note that ends after the offset exactly once and in order, for any window ends; the
  player schedules each note at its own time, never late and never more than a window early, for random block sizes and offsets
  (over a recording fake synth). In Node, 20,000 notes (five times the queue) play to their last second over the real WASM
  module with none refused.
- The long piece in the browser test is generated by `xtask/src/e2e/scores.rs` (6,400 notes in 25 s).
- The end-padding before the playhead stops by itself is 0.1 s; the release tails ring on after it. A browser test of the
  ring-out waits for P.8, whose reverb tail is long enough to observe; the release alone (0.25 s) is over before a test can
  poll it reliably.
- The volume slider is kept in `localStorage`. Its curve is squared, and the meter shows RMS on a −60 to 0 dB scale
  (`audio/level.ts`, property-tested to be monotone and bounded).

## P.5 Tempo scale

- **`mt-core`**: `PerformanceOptions::tempo_scale: Rational` (positive, default 1) multiplies every tempo segment, fermata
  segments included. Property: with scale s, every exact second is the unscaled one divided by s.
- **`mt-io`**: the MIDI importer takes the same scale (`import_scaled`).
- **`mt-server`**: `GET /api/scores/{id}?tempo=P`, P a whole percentage in 25–200; anything else, or an unknown key, is a 400.
  `ScoreView` gains `tempo_percent`; `RollView` gains `initial_quarter_bpm`.
- **`mt-cli`**: `render --tempo P` and `midi --tempo P`.
- **Web**: a 25–200 % slider (step 5) with a readout such as `90 % · ♩ = 72`; `[` and `]` step it. A change refetches the view.
  The playhead keeps its place in the music (`new = old · oldPercent / newPercent`, exact for a uniform scale and the only time
  conversion besides seconds ↔ pixels), and the zoom is scaled by the same ratio so notes keep their width on screen. Playing
  continues from the mapped position.

### Acceptance

- [x] The tempo-map property; a fermata at 50 % lasts twice as long as at 100 %.
- [x] Route tests: `tempo=50` doubles every time; 24, 201, `abc` and unknown keys are 400s; a MIDI score honors the scale.
      Property: the query parser never panics.
- [x] Vitest: the position and zoom mapping round-trips.
- [x] Playwright: the slider changes the request, the readout and the duration, and keeps the playhead's place in the music.

### Done (2026-11-26)

- `TempoMap::scaled` multiplies every segment's tempo, and `tempo_map_for` applies `PerformanceOptions::tempo_scale` last,
  after fermata stretches. Property: the scaled map's exact seconds times the factor equal the unscaled ones, for random maps
  and whole percentages.
- **Departure:** `initial_quarter_bpm` is on `ScoreView`, next to `tempo_percent`, not on `RollView`: both describe how the
  view was performed, not the roll. To read it without performing the score twice, `PianoRoll::from_performance` builds a roll
  from a `Performance` the caller already has (`from_score` now calls it). `MidiImport` gained `initial_tempo`, and
  `import_scaled` refuses a non-positive scale with `MidiError::InvalidTempoScale`.
- `routes/query.rs` is the strict query parser the later steps extend (`expansion`, `tuning`). It percent-decodes keys and
  values, and refuses unknown and repeated keys.
- `mt-cli render` of a `.mid` file honours `--tempo` too.
- The page asks for a new view 150 ms after the slider stops moving, and a counter discards answers that arrive after a newer
  request. The view's zoom is rescaled with the playhead, so notes stay where they were on screen (property-tested in
  `tempo/tempo.test.ts`).

## P.6 Stereo synth

- `Synth::render(left, right)`. Each voice renders into a preallocated scratch block and is added to both channels with
  constant-power pan gains (θ = (p + 1)·π/4; cos θ, sin θ).
- The limiter is linked: one gain from `max(|L|, |R|)`, applied to both, so loud passages cannot shift the image. It stays last
  in the chain.
- The C ABI renders a planar 2 × 128 buffer, and a new `synth_abi_version()` lets the loader refuse a mismatched module. The
  worklet has two output channels.
- `mt-io::wav::write_f32(channels, …)` writes interleaved float WAV; `mt-cli render` writes stereo.
- The default pan spreads voices across ±0.4 in score order.

### Acceptance

- [x] Property: `gL² + gR² = 1`; at pan 0, L and R are bit-identical. A hard-left voice leaves R silent, and limiting is equal
      in both channels.
- [x] Zero allocation in stereo render; determinism; WASM size budget.
- [x] Golden audio regenerated as stereo, justified in the commit (docs/evaluation.md).
- [x] `synth-engine.test.ts` reads both channels; Playwright: the worklet node has two output channels and the meter sees
      sound.

### Done (2026-11-26)

- **Departure: the patch table arrives here, not in P.7.** Per-voice pan needs a per-voice setting in the synth, so
  `mt-synth/src/patch` (16 patches, `PatchId` on every `NoteOn`, `Synth::set_patch`) is built now with gain and pan only; P.7
  adds the timbre parameters to the same table. The C ABI gains `synth_set_param` (gain = 0, pan = 1) and a `patch` argument on
  `synth_schedule`.
- Gain and pan changes are smoothed: each patch's channel gains move toward their target by the segment's share of 5 ms, ramped
  linearly within the segment (segments are at most 128 frames). A test pans a sounding note from centre to hard right and
  checks the left fades rather than drops.
- `mt_server::playback` decides each voice's patch (`patch_of`, voice mod 16) and default pan (`default_pan`, ±0.4 from the top
  voice on the left to the bottom voice on the right, property-tested to be in range and ordered). `VoiceView` carries both and
  `PlaybackView` carries the patch, so the page and `mt-cli render` place voices alike. A test in `mt-cli` checks that the
  server's and the synth's patch counts agree.
- Before regenerating the golden file, each channel of the centred stereo render was checked against the old mono golden times
  cos(π/4): the worst difference was 3×10⁻⁸.
- The level meter shows left and right (`data-left`, `data-right`), fed by a channel splitter after the volume.
- The page refuses a WASM module whose `synth_abi_version()` is not the one it speaks, with a message saying to rebuild.

## P.7 Per-voice timbre

- **`Patch`** = today's `VoiceConfig` plus `gain` and `pan`; the default is exactly today's sound. The synth holds 16 patches;
  `NoteOn` names one. A voice reads its patch while rendering, so the pool stays shared.
- **Live and next-stage parameters.** Wavetable position, morph depth, LFO, gain and pan apply live through a one-pole smoother
  (about 5 ms). ADSR changes apply from the next envelope stage (`Adsr::set_config`).
- **One parameter table in Rust** (`PATCH_PARAMS`: id, name, unit, range, default, scale), with validation and presets.
  `cargo xtask codegen` writes it to `web/src/generated/synth_params.ts`, checked for staleness like `wire.ts`.
- **ABI**: `synth_schedule` takes a patch; `synth_set_param(handle, patch, param, value)`; `synth_wave_preview(handle, morph)`
  renders one cycle for the UI.
- **Wire**: `PlaybackView.voice`; voice *n* plays patch *n* mod 16.
- **UI** (`web/src/timbre/`): one card per voice with its color, preset, mute, solo, gain, pan, and on expanding the wavetable
  position with a live waveform from the synth, morph depth, LFO, and two ADSR editors with draggable points. "Copy to all",
  "Reset". Settings persist per score in `localStorage`.

### Acceptance

- [x] Rust: two patches give different spectra; changing `morph` or `gain` during a note gives no step above a bound; a release
      change during a held note changes its release; out-of-range and non-finite values are refused (property over the whole
      table); zero allocation in `set_param`; the default-patch golden is unchanged.
- [x] Vitest: ADSR editor geometry round-trips and clamps; mute/solo laws (property); parameter coalescing keeps the last
      value.
- [x] Playwright: muting every voice silences the meter; solo of one voice keeps sound; a preset change is sent; settings
      survive a reload.
- [ ] Manual (by ear, owner): changes are heard at once, without clicks.

### Done (2026-11-26), except the check by ear

- `Patch` gained `voice: VoiceConfig`; the table is `mt-synth/src/patch/params.rs` (14 settings, numbers 0–13), presets
  `patch/presets.rs` (Organ, the default, Flute, Principal, Reed, Strings, Pure). `PatchTable` keeps a version per patch, and a
  voice re-reads its envelope times and LFO rate only when its patch's version changes: re-reading every block would turn a
  linear decay into an exponential one. `Adsr::configure` gives a held note a glide to a new sustain level, and a decay may now
  rise (after a raised sustain).
- The wavetable glide is tested on the live position itself (monotone, never more than one smoothing step a sample, arriving):
  a first version of the test bounded the waveform's sample-to-sample change, which a saw's own edge exceeds.
- ABI version 3: `synth_set_param` takes any setting of the table; `synth_wave_preview` draws one cycle of a wavetable position
  (from the table with up to 32 harmonics) for the panel.
- `cargo xtask codegen` writes `web/src/generated/synth_params.ts` (the table, the presets, the ABI version, the patch count
  and the preview size); the hand-written constants of P.6 are gone. xtask now depends on `mt-synth` and `mt-synth-wasm`.
- The page: `timbre/model.ts` (settings, mute/solo, slider scales, storage), `timbre/adsr.ts` (editor geometry),
  `timbre/panel.ts` (DOM), `timbre/wiring.ts` (storage per score, one message per setting per frame, previews from a page-side
  synth instance), `audio/module.ts` (the module compiled once for both).
- A browser test showed the envelope editors start below an 800-pixel window, so the drag test scrolls the canvas into view
  first; nothing was wrong with the editor.

## P.8 Church reverb

A stereo **feedback delay network** (Jot and Chaigne 1991) in `mt-synth/src/reverb/`:

- eight delay lines with mutually prime lengths scaled by a size parameter, each with gain `10^(−3·mᵢ/(RT60·sr))`;
- a Householder feedback matrix `I − (2/N)·11ᵀ`, orthogonal and O(N) per sample;
- a one-pole low-pass in each line, giving separate low and high RT60s, so the tail darkens;
- pre-delay, a short early-reflection tap delay panned left and right, and two orthogonal output tap vectors for decorrelated
  channels.

**Signal flow:** voices → stereo dry bus → dry + wet · reverb(dry) → limiter.

**Controls:** a "Church" checkbox (RT60 about 4.5 s low and 2.5 s high, pre-delay 35 ms, wet 0.35), plus wet, RT60 and size
sliders and a "Room" preset behind a disclosure. They are global parameters in the generated table, set with `synth_set_param`.

**Real time:** delay memory is allocated in `Synth::new`. Toggling ramps the wet gain over 50 ms; the network idles when fully
off and clears its buffers before it turns back on. `clear` clears them. `mt-cli render --reverb church` renders the tail.

### Acceptance

- [x] The impulse response's backward-integrated energy decay gives a mid-band RT60 within 10 % of the target.
- [x] Property: random in-range parameters keep the output finite and decaying below −60 dB within twice the RT60. The matrix
      is orthogonal.
- [x] Reverb off is bit-identical to the path without it; toggling never jumps; L and R tails are decorrelated (|ρ| < 0.3);
      zero allocation; a 128-frame block with 24 voices and the reverb stays well inside 2.67 ms natively.
- [x] Playwright: with "Church" on, the meter still shows sound a second after the last note ends; with it off, the end is
      silent sooner.
- [ ] Manual (by ear, owner): it sounds like a large stone room and never clicks.

### Done (2026-11-27), except the check by ear

- `mt-synth/src/reverb`: eight lines (29.7–73.1 ms at size 1, rounded up to distinct primes in samples), a Householder matrix,
  Jot's one-pole absorbent filter per line from the low and high decay times, a pre-delay, eight early reflections panned
  alternately, and orthogonal left/right output taps. The wet level ramps over 50 ms; fully off, the network stops and is
  cleared before it starts again. A size change clears the network.
- The church preset (4.5 s low, 2.5 s high, 35 ms pre-delay, 0.35 wet, size 1.3) is cited in `reverb/settings.rs`: Martellotta
  et al. (J. Sound Vib., 2016) measured a mid-frequency T30 of 7.1 s in St Peter's, and Cirillo & Martellotta (JASA 118(1),
  2005) surveyed Italian churches. There is also a "Room" preset.
- RT60 measured by Schroeder integration (T30) is within 10 % of the setting at 0.8, 1.5 and 3 s; the treble decays faster than
  the bass with a darker setting; the property over random settings runs 24 cases at 2 kHz (`check_with`), because each case
  renders up to 20 seconds.
- `examples/render_budget.rs` measures, natively in release under WSL2: 24 voices with the church reverb take 47.5 µs per
  128-frame block, 1.8 % of the 2,667 µs budget. It is an example, not a test, because tests never read the clock.
- ABI version 4 (`synth_set_reverb`); the reverb's table and presets are generated into `synth_params.ts`.
  `mt-cli render --reverb church|room` extends the file by the decay time.
- The page: the "Church" checkbox in the header, and under "Reverb" a preset menu and sliders (`web/src/reverb/`), kept in
  `localStorage`. The browser test plays a whole piece at 200 % and checks the level a second after it ends by itself: silent
  without the reverb, sounding with it. This also covers P.4's ring-out, which the release alone was too short to observe. A
  first version of the test seeked past the end of the piece, so its "dry" half passed without playing anything; it now checks
  that the piece ended by itself.

## P.9 Score details

- **Spelled pitch and bar/beat in the hover**: "Alto: C♯4, bar 7 beat 2". `NoteView` gains `pitch` (spelled, from the IR),
  `bar` and `beat`.
- **Fit the pitch axis to the score** (its range plus a margin, instead of the whole piano), with vertical zoom (Ctrl-wheel)
  and a "whole piano" toggle.
- **Fermatas and the beat grid**: `RollView` gains fermata marks and beat lines (from the meter's levels). Beats are drawn as
  faint lines; fermatas as marks in the ruler.
- **How repeats are played**: an expansion menu (`default`, `norep`, as written), via `?expansion=`.

### Acceptance

- [x] Rust: the spelling in `NoteView` matches the IR (C♯4 and D♭4 differ); beat lines fall on the meter's beats in 3/4, 4/4
      and 6/8; route tests for `?expansion=`.
- [x] Vitest: the fitted range contains every note.
- [x] Playwright: the hover names the spelled pitch; choosing `norep` shortens the piece.

### Done (2026-11-27)

- `mt-core/src/score/position.rs`: `Score::bar_position` gives a time's notated bar and its offset from the bar's downbeat, so
  a pickup is the end of its bar (a one-beat pickup in 3/4 is beat 3) and the second unit of a bar split by a repeat sign
  continues the first; a run with a whole unit in it is a bar played again, not a split bar. `Score::beat_times` is the beat
  grid aligned to downbeats. Properties over generated scores: every note's beat lies in `[1, beats in the bar + 1)`, and the
  grid increases and never falls on a unit's start; known values on `pickup_repeat.krn` in `mt-io/tests/positions.rs`.
- `RollNote` carries a `NoteNotation` (spelled sounding pitch, bar, beat, fermata) and `PianoRoll` the beat times; both are
  absent for MIDI, which has no spelling or trusted meter. The wire's `NoteView` and `RollView` carry them; `ScoreView` names
  its expansions and the one played.
- `?expansion=NAME` or `?expansion=none` (as written); a name the score lacks is a 422 that names it. The page's "Repeats" menu
  shows only for a score with expansions.
- The page: the hover reads like "Soprano: F♯4, bar 1, beat 2 · 1.50 to 2.25 s" (`pianoroll/describe.ts`), and the live region
  names spelled pitches. The pitch axis fits the score (its range plus three rows, at least 24 rows) with a "Whole piano"
  switch, and Ctrl-wheel zooms it around the row under the pointer (12 to 128 rows). Beats are faint one-pixel lines; a fermata
  is an arc and dot in the ruler.
- **A bug found by a screenshot:** `display` set by a class (`.control`, `.voices`) overrode the `hidden` attribute, so the
  Voices panel and the Repeats menu were always shown. A global `[hidden] { display: none !important }` fixes it, and a browser
  test now checks both are hidden until they apply.
- The query string is percent-encoded by hand (`%20`, not `URLSearchParams`'s `+`), because the server's strict decoder reads
  `+` as a plus.

## P.10 Loop, deep links, downloads

- **Loop**: drag in the ruler to select a region; playback loops it (the worklet reschedules at the loop end). Escape clears
  it.
- **Deep links**: score, position, tempo, expansion and loop live in the URL fragment; opening a link restores them.
- **Downloads**: `GET /api/scores/{id}/export.mid` and `export.wav` (with the tempo and expansion query), served by the
  existing exporters, and two buttons.

### Acceptance

- [x] Vitest properties: URL state round-trips; loop regions normalize (start < end, inside the piece).
- [x] Route tests for both exports, with their content types and `Content-Disposition`.
- [x] Playwright: a loop brings the playhead back to its start; a deep link restores its state; both downloads arrive and start
      with `MThd` and `RIFF`.

### Done (2026-11-27)

- **The WAV renderer moved to `mt-server::render`** (`render_roll`, `SAMPLE_RATE`), so `mt-cli render` and the download make
  the same sound; the CLI is a thin wrapper. `mt-server` now depends on `mt-synth` (a path dependency of ours, no new external
  one). The WAV is dry: the page's reverb is its own setting.
- **Routes** (`routes/api.rs`): the `/export.mid` and `/export.wav` suffix is split off before the id is decoded; the id lookup
  and query parse are shared with the view (`lookup`); a notated score is performed once (`perform`) and the performance is
  shared by the view and the WAV. Files are named after the id's stem, with anything outside ASCII letters, digits, `-` and `_`
  replaced (`download_stem`), so the header stays valid. `Response` already carried binary bodies and headers.
- **Departure: a MIDI score's `.mid` download is the original file**, and ignores `tempo`. No writer from a roll to MIDI exists
  (`mt_io::midi::export` takes a score), and writing one is IR-adjacent work; its WAV does follow the tempo.
- **Web** (`web/src/link/`): `loop.ts` (`normalizeLoop`, `loopJump`) and `url-state.ts` (`encodeLink`, `decodeLink`) are pure
  and property-tested. A drag in the ruler selects the loop (a drag of no length, a click, clears it); at the loop's end the
  page seeks to its start through `Transport.seek`; Escape clears it. A new performance (another piece or other repeats) clears
  the loop; a tempo change rescales it with the playhead.
- The fragment is `#score=…&t=…&tempo=…&expansion=…&loop=a-b`, defaults left out, written by `replaceState` at most twice a
  second; a pasted fragment (`hashchange`) restores too. A link to a score the server lacks opens the first piece. `data-loop`
  on `#roll` publishes the loop; the two download links carry the tempo and repeats on screen.

## P.11 Historical tunings

- `mt-core::tuning`: 12-TET, quarter-comma meantone, Pythagorean, Werckmeister III, Kirnberger III, Vallotti and just
  intonation (5-limit, relative to a chosen tonic). Regular temperaments (meantone, Pythagorean) work from the **spelled**
  pitch's line-of-fifths position, so G♯ and A♭ differ. Well temperaments are 12-note tables by pitch class, cited from
  published cent values.
- `PlaybackNote` frequencies come from the tuning; the roll keeps the spelled pitch for that. MIDI-imported rolls have no
  spelling and use the pitch-class tables only.
- `?tuning=` on the API, `--tuning` on `mt-cli render`, and a tuning menu with A4's frequency (default 440 Hz; 415 Hz is common
  for Baroque pitch).

### Acceptance

- [x] Properties: octaves are exactly 2:1 in every tuning; regular temperaments have one fifth size everywhere; well
      temperaments ignore spelling; 12-TET matches the old formula; quarter-comma meantone's major third is exactly 5:4.
- [x] Known values against published cent tables, with the source cited in the code.
- [x] Playwright: choosing a tuning changes the request.
- [ ] Manual (by ear, owner): the temperaments sound as they should (a pure major third in meantone, the wolf fifth, the key
      colors of the well temperaments).

### Done (2026-11-27), except the check by ear

- `mt-core/src/tuning/`: `Tuning` (a `Temperament` and the frequency of A4) with `frequency_spelled` and `frequency_midi`.
  Every pitch is placed in cents above MIDI 0 and A4 is the reference, so A4 sounds at exactly the chosen frequency in every
  tuning and 12-TET is the old formula (checked to 1e-12).
- **Positions taken (cited in `tables.rs`):**
  - Regular temperaments (quarter-comma meantone, fifth ⁴√5 = 696.578 cents; Pythagorean, 701.955) read the **spelled** pitch's
    line-of-fifths position: natural letter by its position, plus alteration times the apotome (7 fifths less 4 octaves). A
    bare MIDI number is spelled with the keyboard chain E♭ … G♯ (wolf between G♯ and E♭, as on a meantone keyboard).
  - Well temperaments are 12-value tables by pitch class. **Werckmeister III** is the temperament of *Musicalische Temperatur*
    (1691) with C–G, G–D, D–A and B–F♯ a quarter Pythagorean comma narrow; authors number Werckmeister's temperaments
    differently (Wikipedia's page prints another one under "III (V)"), so the construction is named, and a test rebuilds the
    table from it. **Kirnberger III** is the table printed on Wikipedia, "Kirnberger temperament"; a test rebuilds its fifth
    chains. **Vallotti** is the six-narrow-fifths version commonly called Vallotti (the page says the attribution is disputed
    and prints a second, "original" version we did not take), checked against that page's deviations from 12-TET.
  - **Just intonation** is five-limit, the first symmetric twelve-tone scale of Wikipedia, "Five-limit tuning" (major second
    9:8, minor seventh 16:9, augmented fourth 45:32), above a tonic given as a pitch class; its tonic and every other note sit
    at the ratio above the tonic's 12-TET pitch.
  - MIDI-imported rolls have no spelling, so they use the pitch-class tables only.
- **Not verified against a printed copy:** the Werckmeister III table (derived from the construction, not read from a page in
  this session) and the just-intonation choice of 16:9 over 9:5. Both are named in the code; the owner can change them in one
  place.
- `?tuning=`, `?tonic=` (just only) and `?a4=` (whole hertz, 380–480) join the strict query; `ScoreView` echoes `tuning`,
  `tonic` and `a4_hz`; the WAV download follows them. `mt-cli render` takes `--tuning`, `--tonic` and `--a4` (`midi` refuses
  them).
- The page: a tuning menu, a tonic menu shown for just intonation, an A4 box; `data-tuning` and `data-a4` on `#roll`; the
  tuning is in the downloads and the deep link. The page's list of names is the one place that repeats the Rust list; the
  server answers 400 for a name it does not know, and a browser test selects every menu entry.
- A property test found that a spelling a hundred thousand fifths out overflows a double; the property is limited to ±40 fifths
  (triple-digit sharps are not music), and the shrunk case is kept in `crates/mt-core/tests/regressions/`.

## P.12 Property-based UI exploration

- `web/e2e/explore.spec.ts`: seeded random sequences (with `testing/seeded.ts`) of play, stop, rewind, seek, zoom, scroll,
  tempo, mute, solo, preset, reverb, loop, piece change and Space.
- After each action: no page error or console error; the playhead is finite and within the piece; the Play button's label
  matches the transport; the meter is silent when stopped (after the tail) or fully muted; the title and attribution are shown.
- A failure prints its seed and the action list; a fixed set of seeds runs in `cargo xtask check`, and `MT_E2E_SEEDS` runs
  more.

### Acceptance

- [x] The exploration passes on its fixed seeds; a deliberately broken invariant fails it with a seed that reproduces.

### Done (2026-11-27)

- `src/testing/explore.ts` plans the walk from a seed (`planActions`, 14 actions of the 14 kinds, play twice as likely; unit
  tested for determinism, range and coverage) and reads `MT_E2E_SEEDS` (`seedsFrom`: a seed, a range `1-30` or a list).
  `e2e/explore.spec.ts` carries the actions out (clicks, wheel, Ctrl and Shift, drags in the ruler, selects, Space) and polls
  the invariants after each: no page error or console error or failed request; the playhead finite and within the piece; the
  Play label agreeing with `data-state`; the loop inside the piece; a title and an attribution shown; the meter silent when
  stopped (after a reverb's tail) or when every voice is muted or un-soloed. A failure prints its seed, the actions so far and
  the command that reruns the seed. Seeds 1, 2 and 3 run in `cargo xtask e2e` (so in `check`); seeds 1 to 60 passed once the
  bugs below were fixed.
- **What it found.** (1) A real page bug: a click on the roll to the right of the piece's last note moved the playhead past the
  end (13.1 s of an 8.7 s piece); a click now stops at the end of the piece. (2) Harness mistakes, each a failed seed: Space
  pressed while the Voices button had focus pressed that button (the page handles Space only for the page itself), so the
  action now blurs first; and an action on a control that is not there waited out the whole test timeout, so actions now time
  out in 10 s.
- **The broken invariant, shown once and reverted.** With the playhead invariant tightened to "never past 3 s", seeds 1, 5 and
  6 failed with their action lists (`seed 6, at action 2`: `1. mute`, `2. seek`, with the playhead at 7.688 s), and
  `MT_E2E_SEEDS=6` alone failed again, twice, with the same actions (it tripped at action 2 once and at 3 the other times: the
  audio clock keeps running, so the exact action differs by a step, the seed and the plan do not). The break was then reverted.
  A first version of the hint printed `MT_E2E_SEEDS=6`, which meant "seeds 1 to 6"; a lone number now means that seed.
- Under WSL2 the variable reaches the Windows side only with `WSLENV=MT_E2E_SEEDS/u` (docs/testing.md).

## P.13 Summation kernels

**The idea.** A table truncated at its highest harmonic M is the ideal waveform convolved with the Dirichlet kernel, which
overshoots by about 9 % of the jump at an edge (the Gibbs phenomenon). A summation kernel instead weights harmonic h by w(h).
Write L = M + 1 and x = h/L, so that every tapering kernel reaches 0 at the first harmonic the table leaves out. `shape_tables`
in `crates/mt-synth/src/wavetable/mod.rs` today uses weight 1 (Dirichlet).

| Kernel | w(h) | Cite | Overshoot |
|---|---|---|---|
| Dirichlet (default, today's sound) | 1 | — | about 9 % (Gibbs) |
| Fejér | 1 − x | Fejér (1904), Cesàro means | none (positive kernel) |
| Lanczos σ | sin(πx)/(πx) | Lanczos, *Applied Analysis* (1956) | measured |
| Raised cosine | ½(1 + cos πx) | Hann window; Gottlieb & Shu, SIAM Review 39 (1997) | measured |
| Jackson | [(L−h+1)·cos(πh/(L+1)) + sin(πh/(L+1))·cot(π/(L+1))]/(L+1) | Jackson (1912); Weiße et al., Rev. Mod. Phys. 78, 275 (2006) | none (positive kernel) |
| Gaussian | exp(−½(3x)²) | spectral filtering, truncated at L (weight there ≈ 1.1 %) | measured, small |

- **Global setting.** One kernel for the whole synth, not one per voice.
- **Normalization.** Each weight is divided by w(1): w̃(h) = w(h)/w(1). This keeps the fundamental at its Dirichlet level in
  every table. So the sine shape and every M = 1 table are identical under every kernel, and high notes (small M) do not lose
  3–6 dB. After that, the existing rule applies per shape and per kernel: the peak over every table is 1. Measure how much the
  RMS level differs between kernels and record it in the Done notes. There is no loudness compensation unless the owner asks
  for it.
- **What it should sound like.** The ripple is not heard as ringing. What is heard is the tilt: tapered kernels damp the upper
  harmonics, so they darken the sound, Fejér and Gaussian most. And because the taper scales with M, the timbre moves slightly
  from one table of the ladder to the next. The owner judges this by ear.

**Rust (`mt-synth`)**

- `wavetable/kernel/mod.rs`: `Kernel` (six variants and `ALL`), with `weight(harmonic, highest) -> f64` returning w̃. Each
  formula cites its source in a comment (docs/principles.md: cite the position taken).
- `Wavetables::new(kernel)`. `Default` stays Dirichlet.
  - Dirichlet keeps today's running sum with snapshots, so its tables stay bit-identical.
  - A tapered kernel has to sum each table separately, because its weights depend on M. That is about 40M multiply-adds per
    set.
- `TableBuilder`: fills a preallocated `Wavetables` one bounded chunk at a time (a chunk is a fixed number of 4,096-sample
  harmonic rows).
  - It keeps one shape's tables in a preallocated `f64` scratch area, as `shape_tables` does today, and then scales and narrows
    them.
  - The eager build is this same builder run to completion, so the eager and incremental results are identical by construction.
- `Synth` switching (global):
  - `Synth::new` takes the starting kernel and builds it eagerly. Two table sets are held, about 3.7 MB, plus the scratch area.
  - `set_kernel` starts the build in the spare set, or restarts it if the request changes during a build.
  - Each `render` does at most the budgeted number of rows before rendering. Aim for the switch to complete within about 1 s at
    48 kHz; measure it and record the result.
  - When the build is done, the oscillators crossfade from the old set to the new one over 5 ms, reading both sets as morph
    already reads two shapes (`morphed_sample` in `crates/mt-synth/src/oscillator/mod.rs`). The old set then becomes the spare.
  - `synth_kernel()` reports the active kernel.
- **Parameter.** `kernel` is a global enumerated parameter in P.7's generated table, with option names and one-line
  descriptions. If P.7's table has no enumerated parameters yet, add them here. Bump `synth_abi_version`.
- **CLI.** `mt-cli render --kernel <name>`, with `dirichlet` as the default.

### Web

- A "Summation kernel" dropdown among the global controls, next to volume. Its options come from
  `web/src/generated/synth_params.ts`, with each description as a tooltip.
- The page shows "applying…" until `synth_kernel()` reports the switch.
- The choice is kept in `localStorage` as a global setting, like volume.
- P.7's waveform preview shows the selected kernel, so the ripple at a square's edge can be seen.

### Acceptance

- [x] Properties for every kernel and every table: 0 ≤ w̃ ≤ 1, w̃ is non-increasing in h, and w̃(1) = 1. Dirichlet tables are
      bit-identical to today's, so the default golden is unchanged.
- [x] Both Nyquist invariants (docs/synth.md) hold for every kernel. Extend the existing property tests over `Kernel::ALL`.
- [x] Known values, worked out by hand:
  - Jackson with L = 2 gives g₁ = ½ and g₂ = 0.
  - Lanczos σ at x = ½ is 2/π.
  - Fejér at h = L is 0.
- [x] Overshoot:
  - With raw weights, Fejér and Jackson square and saw sums stay within the ideal waveform's range (no overshoot).
  - Lanczos, raised cosine and Gaussian overshoot less than Dirichlet.
  - The measured values go into the Done notes.
- [x] Switching:
  - After any sequence of render calls, the incremental build equals the eager build bit for bit (property).
  - No render call exceeds its row budget.
  - Rendering allocates nothing while building or crossfading.
  - The crossfade has no step above a bound.
  - Changing the kernel during a build restarts the build.
  - Output is deterministic.
- [x] Timing and size:
  - A 128-frame block with 24 voices, while building, stays well inside 2.67 ms natively.
  - The WASM size budget holds.
- [x] Browser:
  - Vitest: the dropdown model lists the six kernels from the generated table.
  - Playwright: choosing a kernel sends the parameter, the meter still shows sound, and the choice survives a reload.
- [x] Docs: docs/synth.md describes the kernels and the w̃(1) = 1 normalization as table invariants.
- [ ] Manual (owner, by ear): each kernel is distinguishable, and switching while playing does not click.

### Done (2026-11-27)

- **Rust.** `wavetable/kernel` (the six kernels, each formula with its citation), `wavetable/builder` (`TableBuilder`: the
  build in rows, one 4,096-sample pass each; the eager `Wavetables::new(kernel)` is the same builder run to the end). Dirichlet
  keeps its running sum; a tapered kernel sums each table on its own. A naive table-by-table reference build agrees with the
  builder bit for bit for every kernel, and so does any sequence of step sizes (properties). `Synth` holds two table sets and
  the builder's scratch (about 4.6 MB in all), builds 16 rows per `render` call (`BUILD_ROWS_PER_RENDER`), crossfades over 5
  ms, and starts a build again if another kernel is requested (asking for the kernel in use drops the build; a request during
  the crossfade waits for it). C ABI version 5: `synth_set_kernel`, `synth_kernel`. `mt-cli render --kernel NAME`.

- **Overshoot, measured** (raw weights, the peak of the sum against the ideal waveform's peak, so the plain sum's +18 % is the
  Gibbs 9 % of the jump):

  | | Dirichlet | Fejér | Lanczos σ | Raised cosine | Jackson | Gaussian |
  |---|---|---|---|---|---|---|
  | Square, M = 32 | +17.9 % | −1.9 % | +2.4 % | +1.3 % | −0.0 % | +0.1 % |
  | Square, M = 512 | +17.9 % | −0.1 % | +2.2 % | +1.3 % | −0.0 % | +0.0 % |
  | Saw, M = 32 | +14.9 % | −15.1 % | −2.5 % | −4.6 % | −8.0 % | −8.5 % |
  | Saw, M = 512 | +17.7 % | −3.9 % | +1.8 % | +0.9 % | −1.0 % | −0.7 % |

  (`cargo test -p mt-synth overshoot_table -- --ignored --nocapture` prints more.) The negative figures are an undershoot: a
  saw's tapered peak sits below the ideal's, which is the tilt, not a defect.

- **Timing, native release** (`cargo run --release -p mt-synth --example render_budget`): 24 voices and the church reverb take
  45 µs per block (1.7 % of the 2.67 ms budget). While a switch is built the worst block is 79 to 160 µs (3 to 6 %), and the
  switch takes 335 blocks, 0.89 s at 48 kHz. WASM size 72,209 bytes (budget 204,800).

- **Departures from the plan, and why.**
  - *Normalization.* The plan said every M = 1 table is identical under every kernel. That holds for the sine only: a square's
    one-harmonic table is a sine times its shape's peak factor, and the peak rule (peak over every table = 1, per shape)
    depends on the kernel. docs/synth.md and the code say so; a test checks that such a table is proportional to the sine.
  - *Kernel in `SynthConfig`.* The starting kernel is a field of `SynthConfig` (default Dirichlet), not a new argument of
    `Synth::new`, so existing callers and tests keep their calls. `mt_server::render::render_roll` takes a kernel.
  - *Download and link (added after the first commit).* The deep link carries `kernel=` (opening such a link changes the page's
    global setting). The WAV download carries the page's whole sound, not only the kernel: its link has one `sound=` parameter,
    unpadded base64url of a JSON document by setting name
    (`{"v":1,"kernel":"fejer","reverb":{…},"patches":{"3":{"gain":0,…}}}`), which the strict query parser hands to
    `mt_server::render::sound`; an unknown key, a value out of range or a bad patch is a 400. The score's view and the MIDI
    download ignore it.
    - *One choke point.* The document is written from what `Transport` has sent to the synth (`setParam`, `setReverb`,
      `setKernel`), not from the controls, so a control added later is in the download as soon as it is heard live. Mute and
      solo are already gains of 0 there. The link is refreshed when `Transport.settingsVersion` changes. Only values that
      differ from what the server starts with are written (the pan is compared with the voice's own default pan), so the plain
      sound has no `sound=` at all.
    - *Guard.* A Vitest property walks every entry of the generated `PATCH_PARAMS`, `REVERB_PARAMS` and `KERNELS` and fails if
      one is missing from the document; the server test decodes and applies every setting at both ends of its range.
    - *The render.* The settings are applied over the voices' placement, then `Synth::clear` lets the gains jump to them, so a
      muted voice does not leak its first milliseconds. `render_roll` takes a `SoundSettings`; `mt-cli render` still has its
      flags (`--kernel`, `--reverb`) and no per-voice settings.
  - *Not in `PATCH_PARAMS`.* The kernel is not a patch setting: P.7's table had no enumerated settings, and a patch table is
    per voice. It has its own generated table `KERNELS` and its own two ABI functions.
  - *The page's preview.* The waveform preview runs in a silent engine on the main thread, whose tables are built by rendering
    quanta of silence (`settleKernel`, a few hundred ms once per choice). The worklet reports the sounding kernel to the page
    (`data-kernel-active`), and the page shows "applying…" until it matches the choice.
  - *The `check` and fade tests* use a 40-frame fade at 8 kHz; the 5 ms fade at 48 kHz is 240 frames.

- **Not verified:** the check by ear (below). Native timing was measured on WSL2 Linux only; the WASM build's speed in a
  worklet was not measured.

### Alternatives considered

- **PolyBLEP** (Välimäki and Huovilainen, IEEE Signal Processing Magazine 24(2), 2007) works differently: it takes a naive saw
  or square and adds a two-sample polynomial correction at each discontinuity. It is cheap and needs no tables. Not chosen, for
  three reasons:
  - It is not strictly band-limited. Some aliasing remains, worst for high notes, so it would break the output Nyquist
    invariant that docs/synth.md requires and property-tests.
  - It is an oscillator, not a weighting of the tables, so it does not combine with morph and wavetable position (P.7). Each
    morphed shape would need its own correction, and the triangle would need BLAMP.
  - It fixes aliasing, which the tables already avoid, not the Gibbs ripple, which is what the kernels address.

  It is worth revisiting only if the owner relaxes the invariant.

- **All six sets resident** (about 11 MB, instant switching): unnecessary for a global setting.

- **Building on the main thread** with a second WASM instance, then transferring the tables to the worklet: this keeps the
  audio thread free of build work, but it needs a second instance, a transfer protocol and a 1.8 MB copy inside the worklet.
  The chunked builder is simpler and can be tested natively.

- **Not included for now:** Hamming, Blackman, de la Vallée-Poussin and the exponential filter. Each would be one more row in
  the table later.

---

## Not in this track

- **CI**: needs a remote and the owner's go-ahead to push (phase-0.md, "Risks").
- **The Mozart and Joplin files that still fail** `mt-cli check` (chords whose notes have different durations, and the others
  listed in phase-0.md, 0.13): IR work, for Phase 1.
- **Dynamics and expressive timing**: a model's job later.
- **Analysis lanes under the roll**: Phase 2.
