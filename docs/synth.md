# Synth and real-time code

The rules for `mt-synth` and everything on the audio render path.

- `mt-synth` is `#![no_std]` + `alloc`. The render callback does **no allocation, no locks, no I/O, no panics**.

- **Stereo, with patches.** Each note names one of 16 patches (`mt-synth/src/patch`), and the synth mixes each voice into left
  and right with its patch's gain and its pan. The pan law is constant power: θ = (p + 1)·π/4, gains cos θ and sin θ, so a
  centred voice is −3 dB on each side. A host gives each musical voice its own patch, so the two hands of a piano piece can differ; only a score with more voices than patches (a symphony) is gathered by part (staff or instrument), the voices of one part sharing a patch (`mt_playback::playback::PatchLayout`).

- **A patch is the whole sound of a voice**: gain, pan and the `VoiceConfig` (wavetable position, envelope depth, LFO, both
  envelopes). `mt-synth/src/patch/params.rs` is the one table of patch settings (number, key, range, scale); the C ABI
  addresses settings by its numbers and `cargo xtask codegen` writes it to `web/src/generated/synth_params.ts`. A setting is
  never added anywhere else first. A setting's scale is linear, logarithmic, integer or a choice; the last two take whole
  numbers only (`Patch::with` refuses any other), and a choice's labels are written by codegen, so the page shows it as a
  segmented control without hard-coding a label.

- **An envelope's decay and release are linear or exponential** (`amp_curve`, `morph_curve`). Linear is today's sound bit for
  bit. Exponential falls by equal decibels per sample (a string's decay) and ends at the −80 dB floor: the decay at the
  sustain level, the release at silence. The attack stays linear, and a retrigger starts from the current level either way.

- **The filter** (`filter_*`, `mt-synth/src/filter.rs`) is a zero-delay-feedback state-variable filter (Zavalishin, *The Art
  of VA Filter Design*, ch. 4; Simper's arrangement): low-pass, band-pass or high-pass, one per voice, after the oscillator
  and before the loudness envelope. Mode Off skips it, so today's sound is bit for bit. The cutoff is summed in octaves (its
  setting, key tracking from the frequency the synth receives relative to middle C, velocity, the filter's own envelope)
  and converted to hertz once per sample, clamped to [20 Hz, 0.45 × the sample rate]. The cutoff and resonance glide over
  the smoothing time like the wavetable position. The trapezoidal form is the analog filter at a pre-warped cutoff, so the
  response the editor draws (`synth_filter_response`, the same code path as the page's other previews) is the analytic one,
  and a test holds it to the rendered filter within 0.5 dB.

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
  both, bit for bit as before. The copies are placed by a constant-power balance (1, 1 at the middle, so a spread of 0 sounds as
  the mono voice does) and both channels then go through the patch's gain and pan: the spread is the width of the image
  around where the patch puts the voice. The filter keeps one state for a voice with one copy and two (sharing coefficients)
  for a voice with copies.

- **Every live parameter change is smoothed.** A patch setting changed while notes sound moves to its new value over a few
  milliseconds, never in one step (zipper noise and clicks): gain and pan are ramped within each rendered block, and the
  wavetable position and depths glide per sample. Envelope times apply from the next envelope stage, and a held note glides to
  a new sustain level. A voice re-reads its envelopes only when its patch's version changes, because re-reading every block
  would bend a linear decay into a curve.

- **The chain is fixed: voices → patch gain and pan → master gain → reverb → limiter.** The reverb (`mt-synth/src/reverb`, a
  feedback delay network) allocates its delay lines in `Synth::new`; with it off its output is its input, bit for bit, so
  switching it off can never change a golden file. Its settings form a table like the patches' (`REVERB_PARAMS`), set through
  `synth_set_reverb`.

- **The mix is never waveshaped.** A clamp or soft-clipping curve on a dense texture adds distortion that is heard as crackle.
  Loud passages are turned down by the look-ahead limiter in `mt-synth/src/limiter`, which changes only the level, and the
  master gain leaves headroom so that most music never reaches it. The limiter is last in the chain and linked: one gain, from
  the louder channel, for both, so the stereo image never shifts.

- Rendering is deterministic for a given event list, sample rate and seed. Golden-audio tests compare against reference buffers
  with a tolerance, never bit-exact float equality across platforms.

- **A summation kernel weights the harmonics of every table** (`mt-synth/src/wavetable/kernel`, plans/player.md, P.13). A table
  cut off at harmonic M is the ideal waveform convolved with the Dirichlet kernel, which rings at a jump (the Gibbs phenomenon,
  about 18 % of the half-height of a square). A tapering kernel (Fejér, Lanczos σ, raised cosine, Jackson, Gaussian) weights
  harmonic h by w(h) instead, reaching 0 at the first harmonic the table leaves out. Table invariants, all property-tested for
  every kernel:
  - the weight is divided by w(1), so harmonic 1 has weight 1: the fundamental keeps its Dirichlet level, a sine is identical
    under every kernel, and high notes do not lose 3 to 6 dB;
  - 0 ≤ w ≤ 1 and w does not increase with h;
  - the shape's peak rule below holds per kernel (the peak over every table of a shape is 1), so the scale of a shape depends
    on the kernel;
  - both Nyquist limits below hold.

  The kernel is global, not per voice. Dirichlet is the default and today's sound, bit for bit. Another kernel is built in the
  spare table set a few rows per render call (`BUILD_ROWS_PER_RENDER`, about 0.9 s at 48 kHz), then the voices crossfade to it
  over 5 ms; the build allocates nothing, because the scratch area is allocated in `Synth::new`. The C ABI sets it by number
  (`synth_set_kernel`, reported by `synth_kernel`), and `cargo xtask codegen` writes the table of kernels to
  `web/src/generated/synth_params.ts`.

- **The download sounds like the page.** The page's WAV link carries one `sound=` parameter (unpadded base64url of JSON, by
  setting name; `crates/mt-server/src/routes/sound.rs`), written from everything the transport has sent to the synth: the
  kernel, the reverb and every patch setting, mute and solo included. A setting that reaches the synth through the transport
  therefore reaches the download. Never add a second path by which the page changes the sound.

- **Band-limiting has two Nyquist limits.** Both are property-tested.
  - Output: the wavetable chosen for a frequency f contains no harmonic h with h·f > sr/2. This preserves the invariant of the
    original TS synth.
  - Table: an N-sample table holds no harmonic above N/8. A table can represent at most N/2 harmonics. At N/8 there are at
    least 8 samples per cycle of the highest harmonic. Linear interpolation's images of that harmonic are then about 36 dB
    below it ([plans/phase-0.md](../plans/phase-0.md), 0.9).
