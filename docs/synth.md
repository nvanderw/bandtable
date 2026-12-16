# Synth and real-time code

The rules for `mt-synth` and everything on the audio render path.

- `mt-synth` is `#![no_std]` + `alloc`. The render callback does **no allocation, no locks, no I/O, no panics**.

- **Stereo, with patches.** Each note names one of 16 patches (`mt-synth/src/patch`), and the synth mixes each voice into left
  and right with its patch's gain and its pan. The pan law is constant power: θ = (p + 1)·π/4, gains cos θ and sin θ, so a
  centred voice is −3 dB on each side. A host gives each musical voice its own patch, so the two hands of a piano piece can
  differ; only a score with more voices than patches (a symphony) is gathered by part (staff or instrument), the voices of one
  part sharing a patch (`mt_playback::playback::PatchLayout`).

- **A patch is the whole sound of a voice**: gain, pan and the `VoiceConfig` (the wavetable position, level, noise, pulse
  width, filter and unison, up to four envelopes and four LFOs, and sixteen modulation slots). `mt-synth/src/patch/params.rs`
  is the one table of patch settings (number, key, range, scale); the C ABI addresses settings by its numbers and
  `cargo xtask codegen` writes it to `web/src/generated/synth_params.ts`. A setting is never added anywhere else first. A
  setting's scale is linear, logarithmic, integer or a choice; the last two take whole numbers only (`Patch::with` refuses any
  other), and a choice's labels are written by codegen, so the page shows it as a segmented control without hard-coding a
  label.

- **An envelope's decay and release are linear or exponential** (`eg1_curve` … `eg4_curve`). Linear is today's sound bit for
  bit. Exponential falls by equal decibels per sample (a string's decay) and ends at the −80 dB floor: the decay at the
  sustain level, the release at silence. The attack stays linear, and a retrigger starts from the current level either way.

- **The filter** (`filter_*`, `mt-synth/src/filter.rs`) is a zero-delay-feedback state-variable filter (Zavalishin,
  *The Art of VA Filter Design*, ch. 4; Simper's arrangement): low-pass, band-pass or high-pass, one per voice, after the
  oscillator and before the level. Mode Off skips it, so today's sound is bit for bit. The cutoff is summed in octaves (its
  setting, key tracking from the frequency the synth receives relative to middle C, velocity, what the modulation slots add; a
  filter envelope is an envelope routed to the cutoff) and converted to hertz once per sample, clamped to [20 Hz, 0.45 × the
  sample rate]. The cutoff and resonance glide over the smoothing time like the wavetable position. The trapezoidal form is the
  analog filter at a pre-warped cutoff, so the response the editor draws (`synth_filter_response`, the same code path as the
  page's other previews) is the analytic one, and a test holds it to the rendered filter within 0.5 dB.

- **The pulse** (`pulse_width`) plays at the square position of the morph: a saw minus a copy of itself shifted by the width,
  read from the same band-limited saw table, so it obeys both Nyquist limits at every width, has no DC, and is scaled so its
  levels never exceed the square's. At a width of one half the square table itself is read (today's sound). The ratio that
  turns the saw's sum into the square's is read off the tables at a quarter cycle, so it holds for every kernel.

- **Unison** (`unison`, `unison_detune`, `unison_spread`; `mt-synth/src/unison.rs`) is up to seven copies of the note inside
  one pool voice (a fixed array of oscillators), spaced evenly in cents from −d to +d (one exact copy when the count is odd),
  starting a golden-ratio step apart in phase, summed at 1/√N. The count is read when a note starts (so changing it never
  clicks a sounding note); detune and spread glide. The table is chosen for the highest copy (the note's frequency times the
  ratio of a 50-cent detune), so no harmonic of any copy passes Nyquist; `tests/alias_spectrum.rs` holds it.
  **Every voice renders in stereo** into a left and a right scratch buffer: a voice with one copy writes the same sample to
  both, bit for bit as before. The copies are placed by a constant-power balance (1, 1 at the middle, so a spread of 0 sounds
  as the mono voice does) and both channels then go through the patch's gain and pan: the spread is the width of the image
  around where the patch puts the voice. The filter keeps one state for a voice with one copy and two (sharing coefficients)
  for a voice with copies.

- **Noise and modulation** (`noise.rs`, `lfo.rs`, `modulation.rs`, `router.rs`, `movers.rs`). `noise` mixes white noise
  (xoshiro128**, Blackman & Vigna 2018) with the oscillator before the filter. A note's generator is seeded from
  `SynthConfig::seed` and the note's key alone, never from the pool voice it lands in or the frame it is scheduled at, so a
  score has the same noise in the page, in the download and under a smaller pool. **Nothing is wired in.** A patch has up to
  four envelopes (`eg1_*` … `eg4_*`: attack, decay, sustain, release, curve) and four LFOs (`lfo1_*` … `lfo4_*`: rate, shape,
  fade-in), each with an `_on` switch; one that is off is 0 and costs nothing. An LFO's shape is sine, triangle, square, saw,
  or sample and hold, which draws from the note's generator. Sixteen slots route a source (an envelope, an LFO, velocity, the
  key, a value drawn once per note) to a target (pitch, wavetable, pulse width, cutoff, resonance, noise, level, pan) by a
  signed amount, so any source can feed any target by any share (a fifth of an envelope is an amount of 0.2). The default patch
  is one envelope routed to the level and, a little, to the wavetable position. `SOURCES` and `TARGETS` are tables in Rust,
  written by codegen with their labels, units and full scales. Each source is computed once per sample and each target is a
  sum, clamped into range after it. A slot with no source or an amount of zero adds nothing, bit for bit. An amount glides;
  when a slot's source or target changes while a note sounds, the amount ramps to zero, the routing switches and it ramps back,
  so a change never steps. The routing has one level: sources move settings, never other sources.

- **The level is the amplitude, and what keeps a voice sounding.** The output level is the `level` setting plus what the slots
  add to it (clamped to 0 – 1), times the velocity. The default `level` is 0, so a voice is silent unless something raises
  it: envelope 1 is routed to it. A voice sounds, after a note-off, until every envelope routed to the level has finished its
  release. With none routed, the note-off fades the voice out over 5 ms instead (`fades.rs`), so a drone patch ends without a
  click. A voice that a new note steals fades out over its patch's steal fade (2 ms), and the new note's envelopes start from
  zero.

- **FM** (`fm.rs`, `fm_level`, `fm_ratio`, `fm_index`): a sine carrier at the note's frequency, its phase moved by a sine at
  `fm_ratio` times that (Chowning 1973), crossfaded into the oscillator by `fm_level`. At level 0 it does not run, so the
  sound is bit for bit what it was. The index is also a modulation target (FM index, full scale 10), so any envelope or LFO
  can drive it. **No aliasing:** the sidebands reach about `index + 5·∛index + 2` multiples of the modulator (to −80 dB), so
  as often as the pitch is applied the index is capped to the largest one whose sidebands stay under 0.45 of the sample
  rate at the frequency the voice sounds now; low notes keep their whole index and high notes lose brightness. A carrier at
  Nyquist is silent. The alias-spectrum test covers ratios of ¼ to 3½ and indices to 10 at every octave.

- **Mono and legato** (`mono.rs`, `glide.rs`; `voice_mode`, `glide`). A patch in Mono or Legato mode gives its notes one
  voice. Its note-ons and note-offs only change a stack of the notes held (8, the oldest forgotten beyond that); after every
  event of a frame is applied (`Synth::render` settles after each batch), the newest note still held sounds. A note-on on
  the frame of the last note-off, or while a note is held, is **legato**: the voice that sounds moves to the new pitch and
  its envelopes do not start again. A rest releases the voice and the next note starts one. Among notes that start on the
  same frame the highest wins; releasing the sounding note returns to the one held before it. The pitch moves as a glide, in
  semitones from the note's own frequency, added to the pitch the routes give: at once in Mono, linearly in log frequency
  over `glide` seconds in Legato, so it arrives on time whatever the interval. The band limit, the FM carrier and the
  unison all follow it; the filter's key tracking keeps the pitch the note started at. Poly patches never touch this.

- **Analog drift** (`drift.rs`, `drift`): a slow, bounded wander of each unison copy's pitch (up to ±6 cents at 1) and of the
  filter's cutoff (up to ⅙ octave). Each copy and the cutoff has a channel of white noise through a one-pole low-pass of
  about 0.5 Hz, scaled so three standard deviations reach the bound and clamped to it, so the bound always holds. Its own
  generator is seeded from the synth's seed and the note's key with a salt, so the wander is the same in the page and in
  the download and never moves the noise or the LFOs' draws. At 0 nothing runs and the output is bit for bit what it was.
  The table for the note allows for the drift of its highest copy.

- **Wave families** (`wavetable/families.rs`, `wave_family`): Classic (sine, triangle, square, saw: the default, and read by
  the code with the pulse as before), **Sync** (a saw reset at ratios 1 to 8 of the master, 15 frames; its Fourier series is
  closed form, with a sine and a cosine part for each harmonic because the tearing edge has its own phases), **Formant** (8
  frames of three humps fixed in harmonic number) and **Tilt** (8 frames from −12 to −2 dB per octave). The morph's 0 – 3 is
  spread over a family's frames, neighbors crossfaded; each frame is one inverse FFT per table, normalized by its own peak and
  read with its gain for the sine's loudness (below), and obeys both Nyquist limits under every kernel. A family is built
  **on demand**: `Synth::set_patch` gives its storage (the one allocation of the control plane after `new`), the build runs
  over the render calls like a kernel switch, and a voice that asks for it sounds as the classic shapes until it is built. A
  host that renders a whole piece calls `Synth::finish_builds`, and `wave_preview` builds the family it draws at once (a
  preview synth never renders audio). Memory: about 6.9 MB for each of the two table sets per Sync family (15 frames) and about
  3.7 MB for Formant or Tilt (8), none until a patch selects it. The tilt's top slope is −2 dB per octave, not +3: the tables
  are read by linear interpolation, whose image of a flat or rising spectrum is above −80 dB (the alias test's limit).

- **Presets** (`patch/presets.rs`) are whole voices inside every range: organ stops (organ, flute, principal, reed), strings
  and brass, four pads (a string pad, warm saws, glassy sync, a formant choir), synthesizer lines (a pure sine, a bass, a lead,
  and "Switched-On", a mono modular line for chorales), a bell and a soft FM pad. Each names its `PresetGroup`, the section of
  the menu it is listed in (Organ, Orchestral, Pads, Synth, Bells); codegen writes `PRESET_GROUPS`, and the menu keeps the
  order of `PRESETS` within a section, since tests and the golden file index that order. A preset leaves gain, pan and the
  effect sends (the mixer strip) as they are, so a pad's chorus, delay or reverb is the strip's to set. Choosing the Glass or
  Choir pad builds its wave family's tables in the background, as any patch does. `tests/golden_audio.rs` pins the synthesizer
  presets in the crate's `tests/fixtures/audio/presets.f32`; regenerate it with `UPDATE_GOLDEN=1` and say why in the commit.
  The worst case costs about a quarter of a render quantum, in WASM as native.

- **The band limit follows the pitch** (`band.rs`). A pitch route moves a note's frequency while it sounds, so once per
  segment (at most 128 frames) the voice takes the table for the highest frequency the note can reach (its own, its highest
  unison copy, and the most its pitch routes can add, from their set amounts). A table with fewer harmonics is taken at once; a
  brighter one only when the note would still fit it with a 20 % margin, so a vibrato never switches tables back and forth.
  The switch crossfades over 64 samples, reading both tables.

- **Every live parameter change is smoothed.** A patch setting changed while notes sound moves to its new value over a few
  milliseconds, never in one step (zipper noise and clicks): gain and pan are ramped within each rendered block, and the
  wavetable position and depths glide per sample. Envelope times apply from the next envelope stage, and a held note glides to
  a new sustain level. A voice re-reads its envelopes only when its patch's version changes, because re-reading every block
  would bend a linear decay into a curve.

- **The chain is fixed: voices → patch gain and pan → (dry mix + chorus and delay returns) → master gain → reverb →
  limiter.** The reverb (`mt-synth/src/reverb`, a feedback delay network) allocates its delay lines in `Synth::new`; with it
  off its output is its input, bit for bit, so switching it off can never change a golden file. Its settings form a table like
  the patches' (`REVERB_PARAMS`), set through `synth_set_reverb`.

- **Chorus and delay are per-patch sends** (`mt-synth/src/effects`). Each patch has `chorus_send` and `delay_send`, taken after
  its gain and pan and smoothed like them; the voices fill a dry bus and two send buses. The chorus (two swept Hermite-read
  delays in opposite phase, Juno style) and the stereo delay (a note value times the seconds per quarter, a tone low-pass in
  the loop, optional ping-pong, feedback at most 0.95) allocate their lines in `Synth::new`. A unit whose send bus has been
  silent for longer than its tail is skipped, so with every send at 0 the output is the same bit for bit. Their settings are
  a table (`EFFECT_PARAMS`, `synth_set_effect`). The delay's time follows `EventKind::Tempo` events
  (`synth_schedule_tempo`; 120 quarters a minute until the first), and a new time is reached by sliding the read position at
  most 0.2 samples per sample, a tape-like bend, never a jump. A host schedules the tempo of the performance as played:
  the page from `RollView.tempos`, the WAV render from `PianoRoll::tempos`, so both put the echoes in the same places.

- **The mix is never waveshaped.** A clamp or soft-clipping curve on a dense texture adds distortion that is heard as crackle.
  Loud passages are turned down by the look-ahead limiter in `mt-synth/src/limiter`, which changes only the level, and the
  master gain leaves headroom so that most music never reaches it. The limiter is last in the chain and linked: one gain, from
  the louder channel, for both, so the stereo image never shifts.

- Rendering is deterministic for a given event list, sample rate and seed. Golden-audio tests compare against reference buffers
  with a tolerance, never bit-exact float equality across platforms.

- **A summation kernel weights the harmonics of every table** (`mt-synth/src/wavetable/kernel`, plans/archive/player.md, P.13).
  A table cut off at harmonic M is the ideal waveform convolved with the Dirichlet kernel, which rings at a jump (the Gibbs
  phenomenon, about 18 % of the half-height of a square). A tapering kernel (Fejér, Lanczos σ, raised cosine, Jackson,
  Gaussian) weights harmonic h by w(h) instead, reaching 0 at the first harmonic the table leaves out. Table invariants, all
  property-tested for every kernel:
  - the weight is divided by w(1), so harmonic 1 has weight 1: the fundamental keeps its Dirichlet level, a sine is identical
    under every kernel, and high notes do not lose 3 to 6 dB;
  - 0 ≤ w ≤ 1 and w does not increase with h;
  - the shape's peak rule holds per kernel (the peak over every table of a shape is 1, and every sine table peaks at
    exactly 1), so the scale of a shape depends on the kernel;
  - both Nyquist limits below hold.

  **Every table has the sine's loudness** (`wavetable/loudness.rs`, `wavetable/leveling.rs`, `wavetable/levels.rs`;
  plans/archive/synth-polish.md, P.3). At the same peak a saw sounds about 14 dB louder than a sine around middle C: its energy
  is spread over many critical bands, and loudness sums across them (Zwicker & Fastl, *Psychoacoustics*, ch. 8). An energy or
  K-weighted meter misses this and ranks the saw *below* the sine, so the rule uses the loudness of ISO 532-1:2017 for
  stationary sounds (Zwicker's method, free field), our own implementation, which gives the standard's test signal 1 (83.296
  sone) to within 0.001. Each table has a *gain*, kept beside its samples: its harmonics at the note it serves (its
  *reference note*, the geometric middle of its range at a reference rate of 48 kHz) are summed into one-third-octave bands at
  a listening level where a full-scale sine is 70 dB SPL, and the gain that gives it the loudness of a full-scale sine at that
  note is found by bisection, halving −60 to 80 dB 24 times. Loudness rises strictly with gain, so a few secant steps toward
  the root first decide most of the steps without measuring them: about six loudness measurements in place of 24, and the same
  gain to the last bit (plans/property-search.md, G.4). The gain never takes a table above a peak of 1, so the sine (gain
  exactly 1) is the loudest any table can be and the brighter shapes come down, by about 14 dB for a saw at middle C and more
  in the bass, where a sine is barely audible (but see the bass floor below); at the top a table with few harmonics may stay a
  little quieter. A table played above 12.5 kHz, and a table of only rounding (a sync frame at a whole ratio whose harmonics
  all lie past it), have a gain of 1.

  A voice reads its shapes with their gains **at its own pitch**, interpolated in log frequency between the reference notes
  on either side and followed every four samples, so its level is smooth as the pitch glides or wavers. A gain in the
  samples would step at every switch of table instead, by up to about 1.5 dB a table for a saw in the bass. The table read
  is chosen for the note's highest reach and at the synth's own rate, so it may be brighter than the two the gain comes
  from (above 48 kHz it also holds harmonics past hearing); each table keeps its ceiling, one over its peak, and a read
  takes the smaller of the gain and the ceiling, so no table is read past 1 at any pitch or rate. Each frame of a
  morph or family is read with its own gain; the pulse, read from the saw's table, takes the square's; a family not built
  yet sounds as the classic shapes, with their gains. The sound editor's drawing reads the tables without gains, so it
  shows the shape at full height. The default master gain makes up the saw's cut at middle C (`WAVETABLE_MAKE_UP_DB`,
  13.47 dB), so a saw at middle C plays at the level of an unleveled saw and a sine that much louder. With it a four-voice
  chord of the default patch at velocity 0.8 peaks at about 0.7 to 0.8, under the limiter's 0.9; denser textures, and the
  presets that sit above the others' loudness, reach the limiter. The FM pair has no tables to level; its output is lowered
  by the same make-up, so its level does not depend on it.

  **The bass floor.** From the first reference note below middle C (about 210 Hz) down, no table is read with a smaller
  gain than its frame's table there; above it a gain is as the rule gives it. By the rule alone a saw comes down about
  27 dB at 41 Hz against 14 dB at middle C, because almost all of its loudness there is in the upper harmonics; a
  preset's low-pass filter removes them, so without the floor a filtered saw in the bass (Brass) would be far quieter than
  a sine (Pure), while in the treble, where its cut is smaller and key tracking opens the filter, the two match. With the
  floor a saw at 41 Hz comes down about 15 dB, and an unfiltered bright shape in the bass is somewhat louder than a sine
  by the model, as on other synthesizers. The stored gains stay as the rule gives them, and middle C falls between two
  tables above the floor, so the make-up holds. The voice's filter key tracking is measured from the same middle C.

  **Each table is one inverse FFT** (`wavetable/synthesis.rs`, plans/piano-voice.md, V.4): the spectrum's amplitude for each
  harmonic times the kernel's weight for the table's highest harmonic, at that harmonic's bin of a 4,096-point transform
  whose imaginary part is the sine series. The transform is linear, so this is the same table as summing the sines (a test
  holds it within 1e-9 for random spectra and every kernel; the tables, within 1e-6 of the old sum), crossfading two tables
  of one highest harmonic is exactly the table of the interpolated spectrum, and every spectrum shares the phase of a sine
  series. A table's bins all lie below a power of two, so after the bit reversal each is followed by zeros, and the
  transform's first stages, which would only copy it across them, are skipped: a table of 8 harmonics takes 4 of the 12
  stages. A frame's coefficients are taken once for its 28 tables. Before these savings (G.4) a table cost about 36 µs and
  its loudness search about 90 µs, and the whole build, 112 tables, about 14 ms for every kernel; in the debug build of the
  tests, building every table of every kernel and family went from 0.53 s to 0.19 s, the samples and gains bit for bit
  the same.

  The kernel is global, not per voice. Dirichlet is the default: the plain truncated sum, which its tables match to within a
  millionth. Another kernel is built in the spare table set a few rows per render call (`BUILD_ROWS_PER_RENDER`, a row being
  one table's transform or its scaling: 224 rows, about 0.15 s at 48 kHz), then the voices crossfade to it over 5 ms. A wave
  family asked for is built the same way, as a switch to the same kernel with the family added; every frame the tables in use
  already hold for that kernel (the classic shapes, the families built before) is copied in one row instead of built, so only
  the new family is built; the build allocates nothing, because the scratch area is allocated in `Synth::new`. The C ABI sets
  it by number (`synth_set_kernel`, reported by `synth_kernel`), and `cargo xtask codegen` writes the table of kernels to
  `web/src/generated/synth_params.ts`.

- **The download sounds like the page.** The page's WAV link carries one `sound=` parameter (unpadded base64url of JSON, by
  setting name; `crates/mt-server/src/routes/sound.rs`), written from everything the transport has sent to the synth: the
  kernel, the reverb, the chorus and delay (`effects`, from version 2) and every patch setting, mute and solo included. A
  setting that reaches the synth through the transport therefore reaches the download. Never add a second path by which the
  page changes the sound.

- **`web/src/audio/` is the synth's library, not the page's** ([plans/synth-split.md](../plans/synth-split.md)). It imports
  only itself and `generated/synth_params.ts`, whose `SynthNote` and `TempoChange` are its note and tempo types; its tests may
  also import `testing/seeded.ts`. `no-restricted-imports` in `.oxlintrc.json` holds the boundary. The page passes in what is
  its own: where the module and the worklet file are served (`web/src/sound/files.ts`), what follows the synth in the audio
  graph (`web/src/sound/output.ts`: the volume and the meter), and the server's `PlaybackView`, which a type test holds to be
  a `SynthNote`.

- **Band-limiting has two Nyquist limits.** Both are property-tested.
  - Output: the wavetable chosen for a frequency f contains no harmonic h with h·f > sr/2. This preserves the invariant of the
    original TS synth.
  - Table: an N-sample table holds no harmonic above N/8. A table can represent at most N/2 harmonics. At N/8 there are at
    least 8 samples per cycle of the highest harmonic. Linear interpolation's images of that harmonic are then about 36 dB
    below it ([plans/archive/phase-0.md](../plans/archive/phase-0.md), 0.9).
