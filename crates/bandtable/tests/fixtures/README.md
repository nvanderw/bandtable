# Golden audio fixtures

The synth renders these reference files from original test events in [golden_audio.rs](../golden_audio.rs).
Both files contain little-endian `f32` samples at 8 kHz.

- `audio/chord_progression.f32` contains 8,000 stereo frames, interleaved left first, from a fixed sequence of note events.
- `audio/presets.f32` contains 4,000 left-channel samples per preset, starting with "String pad" in `PRESETS`.
  Each preset plays one note at 220 Hz.

Regenerate the files only for an intentional change to the sound with
`UPDATE_GOLDEN=1 cargo test -p bandtable --test golden_audio`. Explain the change in the commit message and identify
the affected presets. See [the synth documentation](../../../../docs/synth.md).
