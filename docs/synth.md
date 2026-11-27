# Synth and real-time code

The rules for `mt-synth` and everything on the audio render path.

- `mt-synth` is `#![no_std]` + `alloc`. The render callback does **no allocation, no locks, no I/O, no panics**.
- **Stereo, with patches.** Each note names one of 16 patches (`mt-synth/src/patch`), and the synth mixes each voice into left and right with its patch's gain and its pan. The pan law is constant power: θ = (p + 1)·π/4, gains cos θ and sin θ, so a centred voice is −3 dB on each side. A host gives each musical voice its own patch (`mt_server::playback::patch_of`).
- **Every live parameter change is smoothed.** A patch setting changed while notes sound moves to its new value over a few milliseconds, ramped within each rendered block, never in one step (zipper noise and clicks).
- **The mix is never waveshaped.** A clamp or soft-clipping curve on a dense texture adds distortion that is heard as crackle. Loud passages are turned down by the look-ahead limiter in `mt-synth/src/limiter`, which changes only the level, and the master gain leaves headroom so that most music never reaches it. The limiter is last in the chain and linked: one gain, from the louder channel, for both, so the stereo image never shifts.
- Rendering is deterministic for a given event list, sample rate and seed. Golden-audio tests compare against reference buffers with a tolerance, never bit-exact float equality across platforms.
- **Band-limiting has two Nyquist limits.** Both are property-tested.
  - Output: the wavetable chosen for a frequency f contains no harmonic h with h·f > sr/2. This preserves the invariant of the original TS synth.
  - Table: an N-sample table holds no harmonic above N/8. A table can represent at most N/2 harmonics. At N/8 there are at least 8 samples per cycle of the highest harmonic. Linear interpolation's images of that harmonic are then about 36 dB below it ([plans/phase-0.md](../plans/phase-0.md), 0.9).
