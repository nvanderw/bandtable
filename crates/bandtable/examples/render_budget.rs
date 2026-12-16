//! How long a 128-frame block takes with every voice sounding and the church reverb on, against
//! the real-time budget of one Web Audio render quantum (128 / 48,000 s ≈ 2.67 ms).
//!
//! A measurement, not a test (tests never read the clock, docs/testing.md). Run it with
//! `cargo run --release -p bandtable --example render_budget`.
#![expect(clippy::print_stdout, reason = "an example reports its measurement on the terminal")]

use std::time::Instant;

use bandtable::{
    EventKind, FilterMode, FmConfig, InvalidSynthConfig, Kernel, NoteKey, PatchId, REVERB_PRESETS, SlotConfig, Source, Synth,
    SynthConfig, SynthEvent, Target, UnisonConfig, Wavetables,
};

const RATE: f32 = 48_000.0;
const BLOCKS: u32 = 20_000;

/// How long building every wavetable of a kernel takes, all at once (what `Synth::new` does).
fn build_time() {
    for kernel in [Kernel::Dirichlet, Kernel::Fejer, Kernel::Gaussian] {
        let runs = 5_u32;
        let start = Instant::now();
        for _ in 0..runs {
            std::hint::black_box(Wavetables::new(kernel));
        }
        println!(
            "building the {kernel:?} tables: {:.1} ms",
            start.elapsed().as_secs_f64() * 1e3 / f64::from(runs)
        );
    }
}

fn main() -> Result<(), InvalidSynthConfig> {
    build_time();
    let config = SynthConfig::default();
    let mut synth = Synth::new(config, RATE)?;
    if let Some(church) = REVERB_PRESETS.first() {
        synth.set_reverb(church.settings).ok();
    }
    // Every voice sounding, held for the whole run, on several patches.
    for key in 0..u32::try_from(config.voices).unwrap_or(24) {
        let kind = EventKind::NoteOn {
            key: NoteKey(key),
            frequency_hz: 110.0 * (1.0 + f32::from(u16::try_from(key).unwrap_or(0)) / 8.0),
            velocity: 0.6,
            patch: PatchId::new(key % 4).unwrap_or(PatchId::FIRST),
        };
        synth.schedule(SynthEvent { frame: 0, kind }).ok();
    }
    let mut left = [0.0_f32; 128];
    let mut right = [0.0_f32; 128];
    let start = Instant::now();
    for _ in 0..BLOCKS {
        synth.render(&mut left, &mut right);
    }
    let per_block = start.elapsed().as_secs_f64() / f64::from(BLOCKS);
    let budget = 128.0 / f64::from(RATE);
    println!(
        "{} voices + church reverb: {:.1} µs per 128-frame block, {:.1}% of the {:.0} µs budget",
        config.voices,
        per_block * 1e6,
        100.0 * per_block / budget,
        budget * 1e6
    );
    filter_cost(&mut synth, budget);
    fm_cost(&mut synth, budget);
    unison_cost(&mut synth, budget);
    switch_cost(&mut synth, budget);
    Ok(())
}

/// The worst case (docs/synth.md, decision 9 of plans/archive/synth-sounds.md): every voice sounding with
/// seven detuned copies, a pulse, the resonant filter and the church reverb. The copies are read
/// when a note starts, so the notes are played again after the patches change.
/// The same block with the FM pair at full level on every patch, its index moved by an envelope.
fn fm_cost(synth: &mut Synth, budget: f64) {
    for index in 0..4 {
        let id = PatchId::new(index).unwrap_or(PatchId::FIRST);
        let mut patch = synth.patch(id);
        patch.voice.fm = FmConfig {
            level: 1.0,
            ratio: 2.5,
            index: 4.0,
        };
        patch.voice.slots[3] = SlotConfig::new(Source::Eg1, 0.3, Target::FmIndex);
        synth.set_patch(id, patch).ok();
    }
    let mut left = [0.0_f32; 128];
    let mut right = [0.0_f32; 128];
    let start = Instant::now();
    for _ in 0..BLOCKS {
        synth.render(&mut left, &mut right);
    }
    let per_block = start.elapsed().as_secs_f64() / f64::from(BLOCKS);
    println!(
        "  with the FM pair and a routed index on every voice: {:.1} µs per block, {:.1}% of the budget",
        per_block * 1e6,
        100.0 * per_block / budget
    );
}

fn unison_cost(synth: &mut Synth, budget: f64) {
    for index in 0..4 {
        let id = PatchId::new(index).unwrap_or(PatchId::FIRST);
        let mut patch = synth.patch(id);
        patch.voice.unison = UnisonConfig {
            copies: 7,
            detune_cents: 25.0,
            spread: 1.0,
        };
        patch.voice.pulse_width = 0.3;
        synth.set_patch(id, patch).ok();
    }
    for key in 100..124_u32 {
        let kind = EventKind::NoteOn {
            key: NoteKey(key),
            frequency_hz: 110.0 * (1.0 + f32::from(u16::try_from(key).unwrap_or(0)) / 16.0),
            velocity: 0.6,
            patch: PatchId::new(key % 4).unwrap_or(PatchId::FIRST),
        };
        synth
            .schedule(SynthEvent {
                frame: synth.frame(),
                kind,
            })
            .ok();
    }
    let mut left = [0.0_f32; 128];
    let mut right = [0.0_f32; 128];
    // The old notes fade out and the new ones start.
    for _ in 0..200 {
        synth.render(&mut left, &mut right);
    }
    let start = Instant::now();
    for _ in 0..BLOCKS {
        synth.render(&mut left, &mut right);
    }
    let per_block = start.elapsed().as_secs_f64() / f64::from(BLOCKS);
    println!(
        "  worst case, seven unison copies and a pulse on every voice: {:.1} µs per block, {:.1}% of the budget",
        per_block * 1e6,
        100.0 * per_block / budget
    );
}

/// The same block with a resonant low-pass on every patch: the filter's cost in every voice.
fn filter_cost(synth: &mut Synth, budget: f64) {
    for index in 0..4 {
        let id = PatchId::new(index).unwrap_or(PatchId::FIRST);
        let mut patch = synth.patch(id);
        patch.voice.filter.mode = FilterMode::LowPass;
        patch.voice.filter.cutoff_hz = 1_200.0;
        patch.voice.filter.resonance = 0.6;
        patch.voice.slots[2] = SlotConfig::new(Source::Eg1, 0.4, Target::Cutoff);
        synth.set_patch(id, patch).ok();
    }
    let mut left = [0.0_f32; 128];
    let mut right = [0.0_f32; 128];
    let start = Instant::now();
    for _ in 0..BLOCKS {
        synth.render(&mut left, &mut right);
    }
    let per_block = start.elapsed().as_secs_f64() / f64::from(BLOCKS);
    println!(
        "  with a resonant low-pass and its envelope on every voice: {:.1} µs per block, {:.1}% of the budget",
        per_block * 1e6,
        100.0 * per_block / budget
    );
}

/// The worst block while the tables of every tapered kernel are built and crossfaded in, and how
/// many blocks the switch takes (plans/archive/player.md, P.13).
fn switch_cost(synth: &mut Synth, budget: f64) {
    let mut left = [0.0_f32; 128];
    let mut right = [0.0_f32; 128];
    for kernel in Kernel::ALL.into_iter().skip(1) {
        synth.set_kernel(kernel);
        let mut worst = 0.0_f64;
        let mut blocks = 0_u32;
        while synth.kernel() != kernel && blocks < 5_000 {
            let start = Instant::now();
            synth.render(&mut left, &mut right);
            worst = worst.max(start.elapsed().as_secs_f64());
            blocks = blocks.saturating_add(1);
        }
        println!(
            "switch to {}: {blocks} blocks ({:.2} s at {RATE} Hz), worst block {:.1} µs, {:.1}% of the budget",
            kernel.key(),
            f64::from(blocks) * 128.0 / f64::from(RATE),
            worst * 1e6,
            100.0 * worst / budget
        );
    }
}
