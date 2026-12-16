//! The real-time contract (docs/synth.md): after `Synth::new`, `schedule` and `render` allocate
//! nothing. A counting global allocator watches every allocation made on the test's own thread.
#![expect(
    unsafe_code,
    reason = "a #[global_allocator] must be an `unsafe impl GlobalAlloc`; this one only counts"
)]

#[cfg(test)]
mod tests {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    use bandtable::{EventKind, Kernel, NoteKey, Patch, PatchId, Synth, SynthConfig, SynthEvent};

    thread_local! {
        /// Allocations made on this thread. A `const` initializer means the cell itself never
        /// allocates, which an allocator's own bookkeeping must not do.
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    }

    /// The system allocator, counting the calls that obtain memory.
    struct Counting;

    fn count() {
        // `try_with`: the cell may already be destroyed while the thread exits.
        let _ = ALLOCATIONS.try_with(|cell| cell.set(cell.get().saturating_add(1)));
    }

    // SAFETY: every method forwards to `System` with the arguments it was given, so `System`'s
    // contract is upheld unchanged; the counting only touches a thread-local `Cell<usize>`.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count();
            // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract, which `System` shares.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            // SAFETY: `pointer` and `layout` come from a matching `alloc` call on this allocator,
            // which forwarded to `System`.
            unsafe { System.dealloc(pointer, layout) }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            count();
            // SAFETY: the caller upholds `GlobalAlloc::alloc_zeroed`'s contract.
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            count();
            // SAFETY: `pointer` and `layout` come from this allocator, and the caller upholds the
            // rest of `GlobalAlloc::realloc`'s contract.
            unsafe { System.realloc(pointer, layout, new_size) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    fn allocations() -> usize {
        ALLOCATIONS.with(Cell::get)
    }

    /// Moves patch 1's pan, wavetable position and release, as a person dragging sliders would.
    fn change_patch(synth: &mut Synth, pan: f32) {
        let changed = Patch {
            gain: 0.8,
            pan,
            ..Patch::default()
        }
        .with(2, 1.0 + pan)
        // The release of envelope 1 (setting 18).
        .and_then(|patch| patch.with(18, 0.3 + pan.abs() / 2.0))
        // A resonant low-pass whose cutoff moves (settings 6, 7 and 8), and envelope 1 and an LFO
        // on it (envelope 1 is source 1 and the cutoff target 3 in slot 3, settings 60 to 62).
        .and_then(|patch| patch.with(6, 1.0))
        .and_then(|patch| patch.with(7, pan.mul_add(600.0, 900.0)))
        .and_then(|patch| patch.with(8, 0.7))
        .and_then(|patch| patch.with(60, 1.0))
        .and_then(|patch| patch.with(61, 0.4))
        .and_then(|patch| patch.with(62, 3.0))
        // LFO 1 on, on the pitch (slot 4, settings 63 to 65).
        .and_then(|patch| patch.with(38, 1.0))
        .and_then(|patch| patch.with(63, 5.0))
        .and_then(|patch| patch.with(64, 0.05))
        .and_then(|patch| patch.with(65, 0.0))
        // The FM pair at half level, a ratio of 2.5 and an index of 6 (settings 104 to 106), with
        // envelope 1 moving the index (slot 5, settings 66 to 68: source 1, FM index is target 8).
        .and_then(|patch| patch.with(104, 0.5))
        .and_then(|patch| patch.with(105, 2.5))
        .and_then(|patch| patch.with(106, 6.0))
        .and_then(|patch| patch.with(66, 1.0))
        .and_then(|patch| patch.with(67, 0.3))
        .and_then(|patch| patch.with(68, 8.0))
        // Drift at full amount (setting 109): a wander of every copy's pitch and of the cutoff.
        .and_then(|patch| patch.with(109, 1.0))
        // A legato patch with a glide (settings 107 and 108): its notes move one voice, held in a stack.
        .and_then(|patch| patch.with(107, 2.0))
        .and_then(|patch| patch.with(108, 0.05))
        // A pulse and a unison of three copies (settings 3, 11, 12 and 13).
        .and_then(|patch| patch.with(3, 0.3))
        .and_then(|patch| patch.with(11, 3.0))
        .and_then(|patch| patch.with(12, 30.0))
        .and_then(|patch| patch.with(13, 1.0))
        .unwrap();
        synth.set_patch(PatchId::new(1).unwrap(), changed).unwrap();
    }

    /// Building another kernel's tables and crossfading to them (plans/archive/player.md, P.13) happen
    /// in render calls, so they must not allocate either.
    #[test]
    fn a_kernel_switch_allocates_nothing() {
        let config = SynthConfig {
            voices: 4,
            queue_capacity: 64,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, 48_000.0).unwrap();
        let mut left = vec![0.0_f32; 128];
        let mut right = vec![0.0_f32; 128];
        let on = EventKind::NoteOn {
            key: NoteKey(1),
            frequency_hz: 220.0,
            velocity: 0.8,
            patch: PatchId::FIRST,
        };
        synth.schedule(SynthEvent { frame: 0, kind: on }).unwrap();
        let before = allocations();
        // Two switches, the second asked for while the first is still being built.
        synth.set_kernel(Kernel::Fejer);
        for round in 0..1_500_u16 {
            if round == 100 {
                synth.set_kernel(Kernel::Jackson);
            }
            synth.render(&mut left, &mut right);
        }
        let after = allocations();
        assert_eq!(synth.kernel(), Kernel::Jackson, "the switch should be done");
        assert_eq!(after - before, 0, "building or crossfading allocated");
        assert!(left.iter().any(|sample| sample.abs() > 0.0));
    }

    #[test]
    fn schedule_and_render_allocate_nothing_after_new() {
        let config = SynthConfig {
            voices: 4,
            queue_capacity: 64,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, 48_000.0).unwrap();
        let mut block = vec![0.0_f32; 128];
        let mut right = vec![0.0_f32; 128];

        // The counter must see an allocation at all, or "zero" below would prove nothing.
        let probe = allocations();
        drop(std::hint::black_box(Vec::<u8>::with_capacity(16)));
        assert!(allocations() > probe, "the counting allocator is not counting");

        let before = allocations();
        // More notes than voices, so stealing and its fade-out are exercised too.
        for key in 0..8_u32 {
            let start = u64::from(key) * 200;
            let frequency_hz = 55.0_f32.mul_add(f32::from(u16::try_from(key).unwrap()), 220.0);
            let on = EventKind::NoteOn {
                key: NoteKey(key),
                frequency_hz,
                velocity: 0.8,
                patch: PatchId::new(key % 3).unwrap(),
            };
            let off = EventKind::NoteOff { key: NoteKey(key) };
            for (frame, kind) in [(start, on), (start + 900, off)] {
                synth.schedule(SynthEvent { frame, kind }).unwrap();
            }
        }
        for round in 0..200_u16 {
            // Patch changes while notes sound are on the audio thread too.
            if round % 20 == 0 {
                change_patch(&mut synth, f32::from(round) / 200.0 - 0.5);
            }
            synth.render(&mut block, &mut right);
        }
        synth.clear();
        synth.render(&mut block, &mut right);
        let after = allocations();

        assert_eq!(after - before, 0, "schedule/render/set_patch allocated");
        assert!(
            block.iter().chain(&right).all(|sample| *sample == 0.0),
            "clear should silence the synth"
        );
    }
}
