# Instruments track: easier instruments from recordings, before the piano

> **Parent:** [plans/README.md](README.md) · **Index:** [plans/README.md](README.md)
> **Status:** Not started (ideas recorded; steps not yet planned in detail) · **Last updated:** 2026-12-15

The [Piano voice](piano-voice.md) track is the hard case: a piano string's overtones run sharp, and a wavetable can only play
exact harmonics. This track records the instruments that do not have that problem, the order to try them in, and the one new
piece of synth they need (a body-resonance filter). Its steps are named here but not yet planned in detail; each gets
acceptance items before work on it starts. The filter, unison, noise and modulation it uses are built once, in the synth sounds
track; see
[synth-sounds.md, "Shared building blocks"](archive/synth-sounds.md#shared-building-blocks).

## Which instruments are easy, and why

**Sustained by the player: exact harmonics.** A bow, a reed, the lips or an air jet feed energy in all the time, and that
nonlinear drive locks every overtone to an exact multiple of the fundamental, even when the tube or string on its own would
resonate slightly out of tune (Fletcher 1978, "mode locking"). Their steady tone repeats exactly, which is what a wavetable is.

**Struck or plucked: free overtones.** Once the hammer or plectrum lets go, each overtone rings at its own natural frequency.
Piano, guitar, harp, bells and timpani are the sharp-overtone cases. Tuned bars are a curiosity in between: a marimba bar is
cut so that its first overtones sit at about 4 and 10 times the fundamental, near integers, so a wavetable could approximate
one.

**The new issue for winds, strings and voices: resonances fixed in hertz.** Bodies and bores boost fixed bands of frequency
(formants) whatever note is played. A wavetable's spectrum moves with the pitch, so on most notes it puts those bands in the
wrong place. Unlike sharp overtones this is fixable, because it is a matter of overtone *levels*, not frequencies:

- **key zones** (piano-voice V.5) correct it to within a few semitones;
- **a filter after the oscillator** corrects it exactly: a small bank of resonant filters set to the instrument's body bands,
  the same for every note. A filter can change each overtone's level but never its frequency, which is why it fixes this
  and not the piano's problem.

## Candidates

| Instrument | Overtones | What is hard | Fit with this project |
|---|---|---|---|
| **Pipe organ** | Exact harmonics, steady tone | Almost nothing: a puff of noise as a pipe speaks ("chiff"); stops combine by addition (8′ + 4′ + mixtures) | Plays the 370 Bach chorales; the church reverb exists (plans/archive/player.md, P.8); today's Organ and Principal presets are a rough version |
| **Harpsichord** | Nearly exact: thin, lightly tensioned strings bend easily, so B is far smaller than a piano's | Plucked, so it fades; **no dynamics at all**, so one set of frames per key; a thump when the plectrum falls back | The Baroque keyboard repertoire (WTC, Bach suites, Couperin, Scarlatti) |
| **Flute, recorder** | Exact; few overtones | Breath noise, vibrato | Solo lines |
| **Clarinet** | Exact; odd harmonics dominate in the low register | Brighter when louder | Chamber music |
| **Oboe, bassoon** | Exact | Fixed body resonances | Baroque continuo and solo lines |
| **Strings, as an ensemble** | Exact | Body resonances, vibrato, bow noise; a section's natural chorus is far more forgiving than a solo violin | The DCML Beethoven and Mozart string quartets |
| **Brass** | Exact | Much brassier at ff | Less of the corpus |
| **Choir** | Exact | Vowels | The chorales are vocal music, but vowels are the hardest part |

## Order

1. **Organ first.** It fits wavetables perfectly, plays the main corpus, and works with the reverb already built. It is the
   right first target for the comparison tool (piano-voice V.2): one frame per zone, no velocity layers, no sharp overtones.
   It shows whether the whole method (measure, build tables, score against recordings) works before the hard case.
2. **Harpsichord second.** It uses the piano's machinery (exponential envelopes, frames over time, key zones) without velocity
   layers and without stretch or overtone groups, which can be added later. A natural stepping stone to the piano.
3. **A body-resonance filter**, which opens up oboe, bassoon, the string ensemble and, later, voices.
4. **Piano last** ([piano-voice.md](piano-voice.md), V.6 onward).

## Open questions for the owner

1. **One track or two?** Piano-voice V.1 to V.5 (recordings, comparison tool, exponential envelopes, inverse-FFT tables, frames
   and zones) do not depend on the instrument. If the organ goes first, those steps move here as shared foundation steps and
   the piano track keeps V.6 onward. Recommended, once the order is agreed.
2. **Recordings.** University of Iowa MIS has many orchestral instruments (winds, brass, strings) besides the piano; organ and
   harpsichord recordings need other sources. Every source's terms are read and recorded before download, as the
   [music-synthesis data rules](https://github.com/nvanderw/music-synthesis/blob/main/docs/data.md) do for scores.
3. **Choosing a sound from the score** is a host's work: music-synthesis gives each musical voice its own patch and gathers a
   score with more voices than patches by part. A later step there could pick the preset from the score's instrumentation:
   organ for chorales, strings for quartets, harpsichord for keyboard works before about 1770.

## Steps

- [ ] **I.1 Organ.** Fit flue stops from recordings: one frame per key zone for the steady tone, a short filtered-noise chiff
  at the onset, and stops combined by adding their spectra at their harmonic numbers (a 4′ stop is harmonic 2, a 2⅔′ stop
  harmonic 3, a mixture several). Scored with the comparison tool; a "Chorale organ" preset; the owner listens.
- [ ] **I.2 Harpsichord.** Frames over time per key zone, one dynamic layer, exponential decay, the plectrum's release thump,
  and the other choirs of strings (a second 8′, a 4′) as added spectra. Measure B on the recordings to confirm that harmonic
  frames suffice; if the bass needs it, take stretch tuning from the piano track.
- [ ] **I.3 Body-resonance filter.** A per-patch bank of the shared resonant filters (synth-sounds S.1), the same for every
      note, and a source-filter fit: a note's log overtone levels split into a part that moves with the pitch (the tables) and
      a part fixed in hertz (the filter), by least squares over all recorded notes of an instrument. Every patch can use it;
      off is today's sound bit for bit.
- [ ] **I.4 Winds.** Flute, recorder, clarinet, oboe and bassoon on top of I.3: breath noise, vibrato, and brightness that
  rises with loudness.
- [ ] **I.5 String ensemble.** On top of I.3: several detuned copies per note for a section's chorus (synth-sounds S.2),
      vibrato and bow noise.
- [ ] **I.6 Brass and choir.** Brightness by dynamics for brass; vowels as I.3 filters for a choir. The least certain step.
