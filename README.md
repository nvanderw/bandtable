# bandtable

Author's note: this is a mostly vibe coded port of a Typescript-based wavetable I wrote a little while ago, but this has a lot of improvements including compiling to WASM with a ready-to-go AudioWorklet. I've been integrating it into a few of my JS pet projects so I figured I may as well release it here. You're welcome, or, sorry about that.

A band-limited wavetable synthesizer: an engine in Rust (`no_std` + `alloc`, no allocation while it renders), the same
engine as a WebAssembly module behind a small C ABI, and an npm package that plays it in a page through an
`AudioWorklet` or renders it in Node. It comes with the property-test harness that tests it, `bandtable-proptest`.

No license has been chosen yet, so nothing is published to crates.io or npm: both are taken from this repository by git
tag. One release is one version: the tag `vX.Y.Z` for the crates, and `web-vX.Y.Z` for the built npm package
([docs/workspace.md](docs/workspace.md), "Releases").

## In a Rust program

```toml
[dependencies]
bandtable = { git = "ssh://git@github.com/nvanderw/bandtable.git", tag = "v0.1.0" }
```

Render one note, middle C for half a second, into a buffer of one second:

```rust
use bandtable::{NoteKey, NoteSpec, PatchId, Synth, SynthConfig, note_events};

fn main() {
    let mut synth = Synth::new(SynthConfig::default(), 48_000.0).expect("the default settings are valid");
    let note = NoteSpec { key: NoteKey(60), frequency_hz: 261.63, velocity: 0.8, patch: PatchId::FIRST };
    synth.schedule_pair(note_events(note, 0, 24_000)).expect("the queue has room");
    let (mut left, mut right) = (vec![0.0_f32; 48_000], vec![0.0_f32; 48_000]);
    for (left, right) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
        synth.render(left, right);
    }
}
```

An audio callback does the same: schedule events at frames, then `render` each block. `Synth::new` builds the wavetables
and allocates; `render` does neither.

## In a page

```json
"dependencies": {
  "bandtable": "git+ssh://git@github.com/nvanderw/bandtable.git#web-v0.1.0"
}
```

The package needs no Rust toolchain: the tag holds the built files. It gives the library (`bandtable`), the worklet file
(`bandtable/worklet.js`) and the module (`bandtable/bandtable.wasm`). The last two are files to serve, not code to import:
the transport is told their addresses. With Vite:

```ts
import { Transport } from "bandtable";
import moduleUrl from "bandtable/bandtable.wasm?url";
import workletUrl from "bandtable/worklet.js?url";

const transport = new Transport({ moduleUrl, workletUrl });
const note = { key: 60, start_seconds: 0, end_seconds: 0.5, frequency_hz: 261.63, velocity: 0.8, patch: 0 };
document.querySelector("button")?.addEventListener("click", () => void transport.play([note], []));
```

The browser starts audio only after a gesture, so `play` is called from one. In Node, `SynthEngine` renders the same
module without a browser: compile `bandtable/bandtable.wasm` and call `schedule` and `render`.

## Working on it

`cargo xtask check` runs every check; `cargo xtask` lists the commands. [AGENTS.md](AGENTS.md) holds the rules,
[docs/](docs/) how the synth and the harness work, and [plans/README.md](plans/README.md) where the work stands.
