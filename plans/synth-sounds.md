# Synth sounds track: synthesizers that sound like synthesizers

> **Parent:** [plans/README.md, "Side tracks"](README.md#phases) · **Index:** [plans/README.md](README.md)
> **Status:** Not started (steps outlined; acceptance items are written before each step starts) · **Last updated:** 2026-12-04

The [Piano voice](piano-voice.md) and [Instruments](instruments.md) tracks imitate acoustic instruments and score themselves
against recordings. This track does the opposite: it aims for the classic character of synthesizers (filter sweeps, detuned
stacks, pulse-width chorusing, FM bells, glide), with no recording to match. The project's rules still hold: no aliasing,
nothing allocated while rendering, every setting in the one patch table and smoothed, and today's sound the default, bit for
bit. It is a **side track, not a roadmap phase**.

## Shared building blocks

Several pieces serve all three tracks. Each is built **once**, in the step named here, and the other plans point to this
table instead of planning their own.

| Block | Built in | Also used by |
|---|---|---|
| Exponential envelopes | [piano-voice V.3](piano-voice.md#v3-exponential-envelopes) | Every track |
| Tables from any spectrum, by inverse FFT | [piano-voice V.4](piano-voice.md#v4-tables-from-any-spectrum-by-inverse-fft) | Instruments (all), S.6 here |
| Resonant filter with its own envelope | S.1 here | Instruments I.3 (body resonances), piano velocity brightness (V.5) |
| Unison: detuned copies with stereo spread | S.2 here | Piano unison strings (V.9), instruments I.5 (string section) |
| Noise source, seeded per note | S.3 here | Piano hammer (V.9), organ chiff (I.1), harpsichord thump (I.2), winds' breath (I.4) |
| Modulation slots (envelopes, LFOs, velocity, key) | S.3 here | Vibrato (I.4, I.5), dynamics-driven brightness (I.4, I.6) |

So whichever track starts first builds these, in this order: exponential envelopes, the filter, unison, noise and modulation.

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
- **"The mix is never waveshaped" stays** (docs/synth.md). Drive inside a voice, before the filter, would be a sound-design
  choice rather than mix clipping, but it still needs oversampling or a table to avoid aliasing; it is not planned here.
- **The chain grows, in a fixed order**: voices → patch gain and pan → master gain → chorus → delay → reverb → limiter.
  Like the reverb, each effect when off passes its input through bit for bit.

## Open questions for the owner

1. **Mono and glide in a polyphonic score.** Each musical voice already has its own patch, and in a chorale or a quartet each
   voice is one line. So a mono patch with glide can simply follow its voice; overlapping notes in the score mean legato.
   Recommended. The alternative is a mono mode that picks the highest or lowest note of a chord.
2. **The tempo-synced delay.** The synth knows seconds, not beats. Either the host sends the delay time in seconds whenever
   the tempo changes (simple; a ritardando bends the echoes slightly, like tape), or the host sends a beat clock (exact;
   more ABI). Recommended: seconds first.
3. **How the page shows the modulation slots.** A full routing matrix is a lot of UI; a few fixed, labelled routes (vibrato,
   filter envelope, PWM LFO) may be enough at first.

## Steps

- [ ] **S.1 Resonant filter.** A zero-delay-feedback state-variable filter (Zavalishin, *The Art of VA Filter Design*):
  low-pass, band-pass and high-pass from one structure, stable under fast modulation. Settings: mode, cutoff, resonance,
  key tracking, velocity amount, and its own ADSR with a signed depth. Properties: off is today's output bit for bit; stable
  for every setting in range, at any rate of change; the low-pass response at DC is 1; cutoff changes are smoothed. A 4-pole
  ladder is a possible second character later.
- [ ] **S.2 Pulse, PWM and unison.** A pulse source from two reads of the saw table, with a width setting the modulation can
  move. Unison of 1 to 7 copies per note with detune and stereo spread, using the constant-power pan law. Properties: the
  pulse at width ½ equals the square table within tolerance; both Nyquist limits hold for every width; unison of 1 is today's
  output. The render cost of a full voice pool at 7 copies is measured (`examples/render_budget.rs`).
- [ ] **S.3 Noise and modulation slots.** A noise source seeded per note from a synth seed (the same open question as piano
  V.9: a small generator of our own in `mt-synth`), with the S.1 filter to color it. A fixed number of modulation slots, each
  a source (two envelopes, two LFOs, velocity, key, a seeded random value per note) with a signed amount and a target (pitch,
  morph, cutoff, resonance, pulse width, level, pan). Fixed slots mean nothing allocates; each slot is rows of the patch
  table. Properties: rendering is identical for the same seed; a slot with amount 0 changes nothing; targets stay in range.
- [ ] **S.4 Chorus and tempo-synced delay.** A chorus of modulated short delays (the Juno style) and a stereo delay whose time
  follows the score's tempo map (open question 2). Delay memory is allocated in `Synth::new`, like the reverb's. Properties:
  off passes input through bit for bit; feedback below 1 always decays; a tempo change never clicks.
- [ ] **S.5 Two-operator FM.** A sine modulating a sine: ratio, index and an envelope on the index. Integer ratios are
  harmonic; other ratios give bells and metallic tones. The index is limited per note so that (index + 1) × modulator
  frequency stays below Nyquist (Carson's rule). Properties: index 0 is a sine; the alias-spectrum test holds at every pitch.
- [ ] **S.6 Sync and designed tables.** Families of tables for hard sync across ratios, and tables from formulas (formant
  humps, spectral tilt), built with the inverse-FFT builder of piano-voice V.4 and swept by the morph. Properties: both
  Nyquist limits for every table of every family.
- [ ] **S.7 Glide and mono mode.** A per-patch mono setting and a glide time; a note that overlaps the previous one in its
  voice slides to its pitch without retriggering the envelopes (open question 1). Properties: glide 0 jumps at once; the
  glide reaches the target pitch in its time; poly patches are unchanged.
- [ ] **S.8 Analog drift.** A tiny, slow, seeded random wander per voice in pitch and cutoff, set by one amount. Properties:
  amount 0 is today's output; the wander stays within its bound; same seed, same wander.
- [ ] **S.9 Presets and the check by ear.** Pads, basses, leads, bells, and a "chorales on a 1970s modular" preset in the
  spirit of Wendy Carlos's *Switched-On Bach* (1968) and Isao Tomita's Debussy albums (1974); our corpus has both composers.
  Designed by ear in that spirit, not copied from any patch. The page's timbre panel groups the new settings (filter, unison,
  modulation, FM, effects); Playwright checks that a preset changes the sound sent to the synth and the download link. The
  owner listens.
