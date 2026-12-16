//! The exported C ABI: a handful of functions over an opaque [`Engine`] handle.
//!
//! Every function is a thin wrapper: it checks the handle for null and calls the safe
//! [`engine`](crate::engine) module, where the logic and its tests live.

use bandtable::WaveFamily;

use crate::engine::{ABI_VERSION, Engine, NoteRequest, Status};

/// The ABI's version ([`ABI_VERSION`]); the loader refuses a module whose version it does not
/// expect.
#[unsafe(no_mangle)]
pub const extern "C" fn synth_abi_version() -> u32 {
    ABI_VERSION
}

/// Builds a synth and returns its handle, or a null pointer if `sample_rate` is invalid. The
/// handle is never freed: a worklet lives as long as its page.
#[unsafe(no_mangle)]
pub extern "C" fn synth_new(sample_rate: f32) -> *mut Engine {
    Engine::new(sample_rate).map_or_else(|_| core::ptr::null_mut(), |engine| Box::into_raw(Box::new(engine)))
}

/// Schedules a note with a patch, with seconds counted from the next sample to render. Returns a
/// [`Status`] code.
///
/// # Safety
///
/// `handle` must be null or a pointer returned by [`synth_new`], with no other reference to it
/// alive during the call (the worklet is single-threaded).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_schedule(
    handle: *mut Engine,
    key: u32,
    start_seconds: f64,
    end_seconds: f64,
    frequency_hz: f32,
    velocity: f32,
    patch: u32,
) -> u32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return Status::NullHandle.code();
    };
    engine
        .schedule(NoteRequest {
            key,
            start_seconds,
            end_seconds,
            frequency_hz,
            velocity,
            patch,
        })
        .code()
}

/// Sets one setting of the reverb. Returns a [`Status`] code.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_set_reverb(handle: *mut Engine, param: u32, value: f32) -> u32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return Status::NullHandle.code();
    };
    engine.set_reverb(param, value).code()
}

/// Sets one setting of the chorus or the delay, by its number in `bandtable::EFFECT_PARAMS`.
/// Returns a [`Status`] code.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_set_effect(handle: *mut Engine, param: u32, value: f32) -> u32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return Status::NullHandle.code();
    };
    engine.set_effect(param, value).code()
}

/// Schedules a tempo change `start_seconds` from the next sample to render, to `seconds_per_quarter`
/// seconds a quarter note (the delay's note values follow it). Returns a [`Status`] code.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_schedule_tempo(handle: *mut Engine, start_seconds: f64, seconds_per_quarter: f32) -> u32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return Status::NullHandle.code();
    };
    engine.schedule_tempo(start_seconds, seconds_per_quarter).code()
}

/// Asks for a summation kernel, by its number in `bandtable::Kernel::ALL`. The synth builds the
/// tables over the next `synth_render` calls and crossfades to them. Returns a [`Status`] code.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_set_kernel(handle: *mut Engine, kernel: u32) -> u32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return Status::NullHandle.code();
    };
    engine.set_kernel(kernel).code()
}

/// The number of the summation kernel the notes are being played with now: the one last asked
/// for once its tables are built, the one before until then. `u32::MAX` for a null handle.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_kernel(handle: *mut Engine) -> u32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    unsafe { handle.as_mut() }.map_or(u32::MAX, |engine| engine.kernel())
}

/// Sets one parameter of one patch. Returns a [`Status`] code.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_set_param(handle: *mut Engine, patch: u32, param: u32, value: f32) -> u32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return Status::NullHandle.code();
    };
    engine.set_param(patch, param, value).code()
}

/// Stops every voice and drops every waiting event.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_clear(handle: *mut Engine) {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    if let Some(engine) = unsafe { handle.as_mut() } {
        engine.clear();
    }
}

/// Draws one cycle of the wavetable and returns a pointer to its samples, valid until the next call.
///
/// The position is `morph` (0 sine to 3 saw in the classic `family` 0; 0 to 3 over the frames of
/// another), with the square played as a pulse of `pulse_width`, drawn as `samples` samples (at
/// most 512). A family that is not built yet is drawn as the classic shapes.
///
/// Returns null for a null handle or too many samples.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_wave_preview(
    handle: *mut Engine,
    family: u32,
    morph: f32,
    pulse_width: f32,
    samples: u32,
) -> *const f32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return core::ptr::null();
    };
    let Ok(samples) = usize::try_from(samples) else {
        return core::ptr::null();
    };
    let family = WaveFamily::from_value(u8::try_from(family).map_or(0.0, f32::from));
    match engine.wave_preview(family, (morph, pulse_width), samples) {
        Some(_) => engine.preview_pointer(),
        None => core::ptr::null(),
    }
}

/// Draws the filter's response in decibels at `samples` log-spaced frequencies from 20 Hz to
/// 20 kHz (at most 512) and returns a pointer to them, valid until the next call.
///
/// Returns null for a null handle, too many samples, or a setting outside the filter's ranges.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_filter_response(
    handle: *mut Engine,
    mode: f32,
    cutoff_hz: f32,
    resonance: f32,
    samples: u32,
) -> *const f32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return core::ptr::null();
    };
    let Ok(samples) = usize::try_from(samples) else {
        return core::ptr::null();
    };
    match engine.filter_response(mode, cutoff_hz, resonance, samples) {
        Some(_) => engine.preview_pointer(),
        None => core::ptr::null(),
    }
}

/// Renders `frames` (at most 128) stereo frames and returns a pointer to them.
///
/// The pointer is valid until the next call. It points at the left channel's `frames` samples,
/// and the right channel's start 128 samples later (planar). Returns null for a null handle or
/// too many frames.
///
/// # Safety
///
/// As for [`synth_schedule`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn synth_render(handle: *mut Engine, frames: u32) -> *const f32 {
    // SAFETY: the caller upholds this function's contract; null is handled by `as_mut`.
    let Some(engine) = (unsafe { handle.as_mut() }) else {
        return core::ptr::null();
    };
    let Ok(frames) = usize::try_from(frames) else {
        return core::ptr::null();
    };
    match engine.render(frames) {
        Some(_) => engine.buffer_pointer(),
        None => core::ptr::null(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_null_handle_is_reported_not_dereferenced() {
        // SAFETY: null is explicitly allowed by every function's contract.
        let scheduled = unsafe { synth_schedule(core::ptr::null_mut(), 1, 0.0, 1.0, 440.0, 1.0, 0) };
        assert_eq!(scheduled, Status::NullHandle.code());
        // SAFETY: as above.
        let set = unsafe { synth_set_param(core::ptr::null_mut(), 0, 0, 1.0) };
        assert_eq!(set, Status::NullHandle.code());
        // SAFETY: as above.
        unsafe { synth_clear(core::ptr::null_mut()) };
        // SAFETY: as above.
        assert!(unsafe { synth_render(core::ptr::null_mut(), 128) }.is_null());
        // SAFETY: as above.
        assert!(unsafe { synth_wave_preview(core::ptr::null_mut(), 0, 0.0, 0.5, 16) }.is_null());
        // SAFETY: as above.
        let reverb = unsafe { synth_set_reverb(core::ptr::null_mut(), 0, 1.0) };
        assert_eq!(reverb, Status::NullHandle.code());
        // SAFETY: as above.
        let effect = unsafe { synth_set_effect(core::ptr::null_mut(), 0, 1.0) };
        assert_eq!(effect, Status::NullHandle.code());
        // SAFETY: as above.
        let tempo = unsafe { synth_schedule_tempo(core::ptr::null_mut(), 0.0, 0.5) };
        assert_eq!(tempo, Status::NullHandle.code());
        // SAFETY: as above.
        let kernel = unsafe { synth_set_kernel(core::ptr::null_mut(), 1) };
        assert_eq!(kernel, Status::NullHandle.code());
        // SAFETY: as above.
        assert_eq!(unsafe { synth_kernel(core::ptr::null_mut()) }, u32::MAX);
    }

    #[test]
    fn synth_new_returns_null_for_invalid_sample_rates() {
        for rate in [0.0, -48_000.0, 6.0, 1e12, f32::NAN, f32::INFINITY] {
            assert!(synth_new(rate).is_null(), "expected null handle for {rate}");
        }
    }

    #[test]
    fn the_whole_abi_round_trips_through_a_handle() {
        let handle = synth_new(8000.0);
        // SAFETY: `handle` comes from `synth_new` and is used by this thread only.
        let scheduled = unsafe { synth_schedule(handle, 1, 0.0, 1.0, 440.0, 1.0, 3) };
        assert_eq!(scheduled, Status::Ok.code());
        // SAFETY: as above.
        let set = unsafe { synth_set_param(handle, 3, 1, -0.5) };
        assert_eq!(set, Status::Ok.code());
        // SAFETY: as above.
        let chosen = unsafe { synth_set_kernel(handle, 1) };
        assert_eq!(chosen, Status::Ok.code());
        // SAFETY: as above.
        let unknown = unsafe { synth_set_kernel(handle, 99) };
        assert_eq!(unknown, Status::InvalidArgument.code());
        // SAFETY: as above.
        assert_eq!(unsafe { synth_kernel(handle) }, 0);
        assert_eq!(synth_abi_version(), ABI_VERSION);
        // SAFETY: as above.
        assert!(!unsafe { synth_wave_preview(handle, 0, 1.0, 0.5, 256) }.is_null());
        // SAFETY: as above.
        assert!(unsafe { synth_wave_preview(handle, 0, 1.0, 0.5, 513) }.is_null());
        // SAFETY: as above.
        assert!(!unsafe { synth_render(handle, 128) }.is_null());
        // SAFETY: as above.
        assert!(unsafe { synth_render(handle, 129) }.is_null());
        // SAFETY: as above.
        unsafe { synth_clear(handle) };
        // SAFETY: `handle` came from `Box::into_raw` in `synth_new` and is not used again.
        drop(unsafe { Box::from_raw(handle) });
    }
}
