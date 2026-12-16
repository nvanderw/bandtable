//! The safe core of the C ABI: a synth plus its fixed render buffer, and the status codes.
//!
//! After [`Engine::new`] nothing allocates, so the WASM linear memory never grows. A growth would
//! detach the worklet's `Float32Array` view of the buffer (the loader re-creates the view if
//! `memory.buffer` has changed, but a steady state is better).

use bandtable::{
    EventKind, InvalidSynthConfig, Kernel, NoteKey, NoteSpec, PATCH_PARAMS, Patch, PatchId, Synth, SynthConfig, SynthEvent,
    WaveFamily, note_events,
};

/// The number of the patch setting with this key.
fn param_id(key: &str) -> Option<u32> {
    PATCH_PARAMS.iter().find(|spec| spec.key == key).map(|spec| spec.id)
}

/// The frames per `AudioWorklet` render quantum, fixed by the Web Audio specification.
pub const RENDER_QUANTUM: usize = 128;

/// The version of the C ABI.
///
/// The loader refuses a module with another version, so a page and a module built from different
/// commits fail clearly instead of misreading each other. Version 2: stereo output, patches
/// (plans/archive/player.md, P.6). Version 3: every patch setting of `bandtable::PATCH_PARAMS`, and the
/// waveform preview (P.7). Version 4: the reverb's settings, `synth_set_reverb` (P.8). Version 5:
/// the summation kernel, `synth_set_kernel` and `synth_kernel` (P.13). Version 6: choice settings
/// and the envelope curves (piano-voice V.3). Version 7: the filter's settings and
/// `synth_filter_response` (synth sounds, S.1). Version 8: pulse width and unison, and the pulse
/// width an argument of `synth_wave_preview` (S.2). Version 9: noise, the second LFO and the
/// modulation slots (S.3). Version 10: `synth_set_effect` and `synth_schedule_tempo` (S.4).
/// Version 15: the wave family an argument of `synth_wave_preview` (S.6).
pub const ABI_VERSION: u32 = 15;

/// The most samples `synth_wave_preview` draws.
pub const PREVIEW_MAX: usize = 512;

/// The result of a call across the C ABI. The numbers are part of the ABI and never change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Status {
    /// The call succeeded.
    Ok = 0,
    /// The synth's event queue is full; nothing was scheduled.
    QueueFull = 1,
    /// The handle was null.
    NullHandle = 2,
    /// An argument was not finite, negative, or an end before its start.
    InvalidArgument = 3,
}

impl Status {
    /// The code that crosses the ABI.
    #[must_use]
    pub const fn code(self) -> u32 {
        match self {
            Self::Ok => 0,
            Self::QueueFull => 1,
            Self::NullHandle => 2,
            Self::InvalidArgument => 3,
        }
    }
}

/// A rendered planar stereo audio slice pair `(left, right)`.
pub type StereoBlock<'a> = (&'a [f32], &'a [f32]);

/// A note to schedule, in seconds from the next sample to render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteRequest {
    /// The note's identity; unisons are distinct keys.
    pub key: u32,
    /// When it starts.
    pub start_seconds: f64,
    /// When it is released.
    pub end_seconds: f64,
    /// Its pitch in hertz.
    pub frequency_hz: f32,
    /// Its loudness, 0 to 1.
    pub velocity: f32,
    /// The patch it plays with, below `bandtable::PATCH_COUNT`.
    pub patch: u32,
}

/// A synth and the buffer it renders into.
#[derive(Debug)]
pub struct Engine {
    synth: Synth,
    /// Planar stereo: the left channel's quantum, then the right's.
    buffer: [f32; 2 * RENDER_QUANTUM],
    /// One cycle of a wavetable position, for the page to draw.
    preview: [f32; PREVIEW_MAX],
}

impl Engine {
    /// Builds the engine after validating `sample_rate`. The only allocation: tables, voices and
    /// the event queue.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidSynthConfig`] if `sample_rate` is outside valid audio bounds.
    pub fn new(sample_rate: f32) -> Result<Self, InvalidSynthConfig> {
        Ok(Self {
            synth: Synth::new(SynthConfig::default(), sample_rate)?,
            buffer: [0.0; 2 * RENDER_QUANTUM],
            preview: [0.0; PREVIEW_MAX],
        })
    }

    /// Draws one cycle of the wavetable at `shape` (the morph position and the pulse width the
    /// square is played with) into the preview buffer and returns it, or `None` for more than
    /// [`PREVIEW_MAX`] samples.
    pub fn wave_preview(&mut self, family: WaveFamily, shape: (f32, f32), samples: usize) -> Option<&[f32]> {
        let out = self.preview.get_mut(..samples)?;
        self.synth.wave_preview(family, shape, out);
        self.preview.get(..samples)
    }

    /// Draws the filter's response in decibels at `samples` log-spaced frequencies from 20 Hz to
    /// 20 kHz into the preview buffer and returns it. `None` for more than [`PREVIEW_MAX`]
    /// samples, or a setting outside the filter's ranges.
    pub fn filter_response(&mut self, mode: f32, cutoff_hz: f32, resonance: f32, samples: usize) -> Option<&[f32]> {
        let patch = Patch::default()
            .with(param_id("filter_mode")?, mode)
            .ok()?
            .with(param_id("filter_cutoff")?, cutoff_hz)
            .ok()?
            .with(param_id("filter_resonance")?, resonance)
            .ok()?;
        let filter = patch.voice.filter;
        let out = self.preview.get_mut(..samples)?;
        bandtable::filter_response_curve(
            filter.mode,
            (filter.cutoff_hz, filter.resonance),
            self.synth.sample_rate(),
            out,
        );
        self.preview.get(..samples)
    }

    /// The address of the preview buffer.
    #[must_use]
    pub const fn preview_pointer(&self) -> *const f32 {
        self.preview.as_ptr()
    }

    /// Schedules a note's on and off events, converting seconds to frames.
    ///
    /// Seconds count from the next sample to render, so the loader schedules a whole piece
    /// right after `clear` and it starts immediately.
    pub fn schedule(&mut self, request: NoteRequest) -> Status {
        let finite = request.start_seconds.is_finite()
            && request.end_seconds.is_finite()
            && request.frequency_hz.is_finite()
            && request.velocity.is_finite();
        if !finite || request.start_seconds < 0.0 || request.end_seconds < request.start_seconds {
            return Status::InvalidArgument;
        }
        let Some(patch) = PatchId::new(request.patch) else {
            return Status::InvalidArgument;
        };
        let note = NoteSpec {
            key: NoteKey(request.key),
            frequency_hz: request.frequency_hz,
            velocity: request.velocity,
            patch,
        };
        let events = note_events(
            note,
            self.synth.frame_after(request.start_seconds),
            self.synth.frame_after(request.end_seconds),
        );
        match self.synth.schedule_pair(events) {
            Ok(()) => Status::Ok,
            Err(_) => Status::QueueFull,
        }
    }

    /// Stops every voice and drops every waiting event (the stop button).
    pub fn clear(&mut self) {
        self.synth.clear();
    }

    /// Renders `frames` frames into the internal buffer and returns the left and right channels,
    /// or `None` if `frames` is more than [`RENDER_QUANTUM`]. The buffer is planar: the left
    /// channel at its start, the right [`RENDER_QUANTUM`] samples after it.
    pub fn render(&mut self, frames: usize) -> Option<StereoBlock<'_>> {
        if frames > RENDER_QUANTUM {
            return None;
        }
        let (left_half, right_half) = self.buffer.split_at_mut(RENDER_QUANTUM);
        self.synth.render(left_half.get_mut(..frames)?, right_half.get_mut(..frames)?);
        let (left, right) = self.buffer.split_at(RENDER_QUANTUM);
        Some((left.get(..frames)?, right.get(..frames)?))
    }

    /// Sets one setting of the reverb, by its number in `bandtable::REVERB_PARAMS`.
    /// `InvalidArgument` for an unknown setting or a value out of range; nothing changes then.
    pub fn set_reverb(&mut self, param: u32, value: f32) -> Status {
        let changed = self.synth.reverb().with(param, value);
        match changed.and_then(|settings| self.synth.set_reverb(settings)) {
            Ok(()) => Status::Ok,
            Err(_) => Status::InvalidArgument,
        }
    }

    /// Sets one setting of the chorus or the delay, by its number in `bandtable::EFFECT_PARAMS`.
    /// `InvalidArgument` for an unknown setting or a value out of range; nothing changes then.
    pub fn set_effect(&mut self, param: u32, value: f32) -> Status {
        let changed = self.synth.effects().with(param, value);
        match changed.and_then(|settings| self.synth.set_effects(settings)) {
            Ok(()) => Status::Ok,
            Err(_) => Status::InvalidArgument,
        }
    }

    /// Schedules a tempo change `start_seconds` from the next sample to render: from then on a
    /// quarter note lasts `seconds_per_quarter` seconds, and the delay's note values follow.
    /// `InvalidArgument` for a time that is negative or not finite, or a tempo that is not
    /// positive and finite.
    pub fn schedule_tempo(&mut self, start_seconds: f64, seconds_per_quarter: f32) -> Status {
        let valid =
            start_seconds.is_finite() && start_seconds >= 0.0 && seconds_per_quarter.is_finite() && seconds_per_quarter > 0.0;
        if !valid {
            return Status::InvalidArgument;
        }
        let event = SynthEvent {
            frame: self.synth.frame_after(start_seconds),
            kind: EventKind::Tempo { seconds_per_quarter },
        };
        match self.synth.schedule(event) {
            Ok(()) => Status::Ok,
            Err(_) => Status::QueueFull,
        }
    }

    /// Asks for the summation kernel with this number in `bandtable::Kernel::ALL`. The synth
    /// builds its tables over the next render calls and crossfades to them; [`Engine::kernel`]
    /// reports the switch when it is done. `InvalidArgument` for an unknown number.
    pub fn set_kernel(&mut self, index: u32) -> Status {
        match Kernel::from_index(index) {
            Some(kernel) => {
                self.synth.set_kernel(kernel);
                Status::Ok
            }
            None => Status::InvalidArgument,
        }
    }

    /// The number of the kernel the notes are being played with now.
    #[must_use]
    pub const fn kernel(&self) -> u32 {
        self.synth.kernel().index()
    }

    /// Sets one setting of one patch, by its number in `bandtable::PATCH_PARAMS`.
    /// `InvalidArgument` for an unknown patch or parameter, or a value out of range; nothing
    /// changes then.
    pub fn set_param(&mut self, patch: u32, param: u32, value: f32) -> Status {
        let Some(id) = PatchId::new(patch) else {
            return Status::InvalidArgument;
        };
        let changed = self.synth.patch(id).with(param, value);
        match changed.and_then(|settings| self.synth.set_patch(id, settings)) {
            Ok(()) => Status::Ok,
            Err(_) => Status::InvalidArgument,
        }
    }

    /// The address of the render buffer, for the host to read the rendered samples from.
    #[must_use]
    pub const fn buffer_pointer(&self) -> *const f32 {
        self.buffer.as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use bandtable::EFFECT_PARAMS;

    use super::*;

    fn request(start: f64, end: f64) -> NoteRequest {
        NoteRequest {
            key: 1,
            start_seconds: start,
            end_seconds: end,
            frequency_hz: 440.0,
            velocity: 1.0,
            patch: 0,
        }
    }

    /// The loudest sample of each channel over `quanta` render quanta.
    fn loudest_stereo(engine: &mut Engine, quanta: usize) -> (f32, f32) {
        let mut peaks = (0.0_f32, 0.0_f32);
        for _ in 0..quanta {
            let (left, right) = engine.render(RENDER_QUANTUM).unwrap();
            let peak = |samples: &[f32], from: f32| samples.iter().fold(from, |peak, sample| peak.max(sample.abs()));
            peaks = (peak(left, peaks.0), peak(right, peaks.1));
        }
        peaks
    }

    fn loudest(engine: &mut Engine, quanta: usize) -> f32 {
        let (left, right) = loudest_stereo(engine, quanta);
        left.max(right)
    }

    /// Parameter numbers from the table, by key.
    fn param(key: &str) -> u32 {
        param_id(key).unwrap()
    }

    const PARAM_GAIN: &str = "gain";
    const PARAM_PAN: &str = "pan";

    #[test]
    fn the_reverb_keeps_sound_going_after_the_notes_end() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert_eq!(engine.set_reverb(0, 1.0), Status::Ok);
        assert_eq!(engine.set_reverb(1, 9.0), Status::InvalidArgument);
        assert_eq!(engine.set_reverb(99, 0.0), Status::InvalidArgument);
        assert_eq!(engine.schedule(request(0.0, 0.1)), Status::Ok);
        // The note and its 250 ms release are over by 0.5 s (32 quanta); the church is not.
        loudest(&mut engine, 32);
        assert!(loudest(&mut engine, 8) > 1e-3);
        let mut dry = Engine::new(8000.0).unwrap();
        assert_eq!(dry.schedule(request(0.0, 0.1)), Status::Ok);
        loudest(&mut dry, 32);
        assert!(loudest(&mut dry, 8) < 1e-4);
    }

    #[test]
    fn the_abi_version_is_five_and_parameter_numbers_are_stable() {
        assert_eq!(ABI_VERSION, 15);
        assert_eq!((param(PARAM_GAIN), param(PARAM_PAN)), (0, 1));
    }

    #[test]
    fn a_kernel_is_chosen_by_number_and_reported_once_built() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert_eq!(engine.kernel(), Kernel::Dirichlet.index());
        let unknown = u32::try_from(Kernel::ALL.len()).unwrap();
        assert_eq!(engine.set_kernel(unknown), Status::InvalidArgument);
        assert_eq!(engine.set_kernel(Kernel::Fejer.index()), Status::Ok);
        // Not at once: the tables are built over the next render calls.
        assert_eq!(engine.kernel(), Kernel::Dirichlet.index());
        for _ in 0..1_000 {
            engine.render(RENDER_QUANTUM).unwrap();
        }
        assert_eq!(engine.kernel(), Kernel::Fejer.index());
    }

    #[test]
    fn every_setting_of_the_table_can_be_set_at_its_ends_and_not_beyond() {
        let mut engine = Engine::new(8000.0).unwrap();
        for spec in &PATCH_PARAMS {
            assert_eq!(engine.set_param(2, spec.id, spec.min), Status::Ok, "{}", spec.key);
            assert_eq!(engine.set_param(2, spec.id, spec.max), Status::Ok, "{}", spec.key);
            let beyond = spec.max + 1.0;
            assert_eq!(engine.set_param(2, spec.id, beyond), Status::InvalidArgument, "{}", spec.key);
        }
    }

    #[test]
    fn effects_and_tempo_are_set_by_number_and_refused_out_of_range() {
        let mut engine = Engine::new(48_000.0).unwrap();
        for spec in &EFFECT_PARAMS {
            assert_eq!(engine.set_effect(spec.id, spec.min), Status::Ok, "{}", spec.key);
            assert_eq!(engine.set_effect(spec.id, spec.max), Status::Ok, "{}", spec.key);
            assert_eq!(
                engine.set_effect(spec.id, spec.max + 1.0),
                Status::InvalidArgument,
                "{}",
                spec.key
            );
        }
        assert_eq!(engine.set_effect(99, 0.0), Status::InvalidArgument);
        assert_eq!(engine.set_effect(3, 2.5), Status::InvalidArgument, "a note value is whole");
        assert_eq!(engine.schedule_tempo(0.0, 0.5), Status::Ok);
        for (seconds, tempo) in [
            (-1.0, 0.5),
            (f64::NAN, 0.5),
            (0.0, 0.0),
            (0.0, -1.0),
            (0.0, f32::NAN),
            (0.0, f32::INFINITY),
        ] {
            assert_eq!(
                engine.schedule_tempo(seconds, tempo),
                Status::InvalidArgument,
                "{seconds} {tempo}"
            );
        }
    }

    #[test]
    fn the_filter_response_is_drawn_for_a_valid_setting_and_refused_otherwise() {
        let mut engine = Engine::new(48_000.0).unwrap();
        let low_pass = engine.filter_response(1.0, 1000.0, 0.0, 128).unwrap().to_vec();
        assert!(low_pass[0].abs() < 0.1, "unity gain far below the cutoff");
        assert!(low_pass[127] < -40.0, "well down far above it");
        let off = engine.filter_response(0.0, 1000.0, 0.0, 128).unwrap().to_vec();
        assert!(off.iter().all(|db| *db == 0.0));
        assert!(engine.filter_response(1.0, 1000.0, 0.0, PREVIEW_MAX + 1).is_none());
        assert!(
            engine.filter_response(1.5, 1000.0, 0.0, 16).is_none(),
            "a mode is a whole number"
        );
        assert!(engine.filter_response(1.0, 10.0, 0.0, 16).is_none(), "below 20 Hz");
        assert!(engine.filter_response(1.0, 1000.0, 2.0, 16).is_none());
        assert!(engine.filter_response(1.0, f32::NAN, 0.0, 16).is_none());
    }

    #[test]
    fn the_preview_is_one_cycle_of_the_chosen_shape() {
        let mut engine = Engine::new(8000.0).unwrap();
        let sine = engine.wave_preview(WaveFamily::Classic, (0.0, 0.5), 256).unwrap().to_vec();
        // A sine starts at zero and peaks a quarter of the way through.
        assert!(sine[0].abs() < 1e-3);
        assert!(sine[64] > 0.9);
        let square = engine.wave_preview(WaveFamily::Classic, (2.0, 0.5), 256).unwrap().to_vec();
        assert!(sine.iter().zip(&square).any(|(a, b)| (a - b).abs() > 0.1));
        // A narrow pulse spends most of its cycle low; the square spends half of it high.
        let pulse = engine.wave_preview(WaveFamily::Classic, (2.0, 0.2), 256).unwrap().to_vec();
        let high = |samples: &[f32]| samples.iter().filter(|sample| **sample > 0.0).count();
        assert!(high(&pulse) * 3 < high(&square) * 2, "{} vs {}", high(&pulse), high(&square));
        assert!(
            engine
                .wave_preview(WaveFamily::Classic, (0.0, 0.5), PREVIEW_MAX + 1)
                .is_none()
        );
    }

    #[test]
    fn a_patch_panned_hard_right_sounds_only_on_the_right() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert_eq!(engine.set_param(5, param(PARAM_PAN), 1.0), Status::Ok);
        engine.clear();
        let note = NoteRequest {
            patch: 5,
            ..request(0.0, 1.0)
        };
        assert_eq!(engine.schedule(note), Status::Ok);
        let (left, right) = loudest_stereo(&mut engine, 20);
        assert!(left < 1e-6 && right > 0.01, "{left} {right}");
    }

    #[test]
    fn bad_patches_and_parameters_are_refused() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert_eq!(engine.set_param(16, param(PARAM_PAN), 0.0), Status::InvalidArgument);
        assert_eq!(engine.set_param(0, 9_999, 0.0), Status::InvalidArgument);
        assert_eq!(engine.set_param(0, param(PARAM_PAN), 2.0), Status::InvalidArgument);
        assert_eq!(engine.set_param(0, param(PARAM_GAIN), f32::NAN), Status::InvalidArgument);
        let note = NoteRequest {
            patch: 16,
            ..request(0.0, 1.0)
        };
        assert_eq!(engine.schedule(note), Status::InvalidArgument);
    }

    #[test]
    fn status_codes_are_stable() {
        assert_eq!(Status::Ok.code(), 0);
        assert_eq!(Status::QueueFull.code(), 1);
        assert_eq!(Status::NullHandle.code(), 2);
        assert_eq!(Status::InvalidArgument.code(), 3);
    }

    #[test]
    fn seconds_become_frames_at_the_sample_rate() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert_eq!(engine.schedule(request(0.5, 1.0)), Status::Ok);
        // The note-on is at frame 4000 = 31.25 quanta: 31 quanta are silent.
        assert!(loudest(&mut engine, 31) < f32::EPSILON);
        assert!(loudest(&mut engine, 8) > 0.01);
    }

    #[test]
    fn invalid_arguments_are_rejected_and_schedule_nothing() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert_eq!(engine.schedule(request(f64::NAN, 1.0)), Status::InvalidArgument);
        assert_eq!(engine.schedule(request(-1.0, 1.0)), Status::InvalidArgument);
        assert_eq!(engine.schedule(request(2.0, 1.0)), Status::InvalidArgument);
        let mut infinite = request(0.0, 1.0);
        infinite.frequency_hz = f32::INFINITY;
        assert_eq!(engine.schedule(infinite), Status::InvalidArgument);
        assert_eq!(engine.synth.queued(), 0);
    }

    #[test]
    fn a_full_queue_reports_queue_full_and_never_splits_a_pair() {
        let mut engine = Engine::new(8000.0).unwrap();
        let capacity = engine.synth.queue_capacity();
        for _ in 0..capacity.div_euclid(2) {
            assert_eq!(engine.schedule(request(0.0, 1.0)), Status::Ok);
        }
        assert_eq!(engine.schedule(request(0.0, 1.0)), Status::QueueFull);
        assert_eq!(engine.synth.queued(), capacity);
    }

    #[test]
    fn render_refuses_more_than_one_quantum() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert!(engine.render(RENDER_QUANTUM + 1).is_none());
        let lengths = |rendered: Option<StereoBlock<'_>>| rendered.map(|(l, r)| (l.len(), r.len()));
        assert_eq!(lengths(engine.render(RENDER_QUANTUM)), Some((RENDER_QUANTUM, RENDER_QUANTUM)));
        assert_eq!(lengths(engine.render(0)), Some((0, 0)));
    }

    #[test]
    fn clear_silences_everything() {
        let mut engine = Engine::new(8000.0).unwrap();
        assert_eq!(engine.schedule(request(0.0, 10.0)), Status::Ok);
        engine.render(RENDER_QUANTUM);
        engine.clear();
        assert!(loudest(&mut engine, 1) < f32::EPSILON);
    }

    #[test]
    fn invalid_sample_rate_is_rejected_at_construction() {
        for rate in [0.0, -48_000.0, 6.0, 1e12, f32::NAN, f32::INFINITY] {
            assert!(
                matches!(Engine::new(rate), Err(InvalidSynthConfig::InvalidSampleRate)),
                "expected rejection for {rate}"
            );
        }
    }
}
