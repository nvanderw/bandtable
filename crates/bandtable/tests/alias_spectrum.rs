//! Alias-spectrum tests (plans/archive/phase-0.md, 0.9): render steady tones through the whole synth and
//! check in the frequency domain that nothing but the tone's own harmonics is audible.
//!
//! The spectrum uses a 4-term Blackman–Harris window (sidelobes below −92 dB), so leakage of a
//! partial cannot be mistaken for an alias. Every spectral peak that is not within a few bins of
//! a harmonic of the fundamental is an alias or an interpolation image, and must be at least
//! 80 dB below the fundamental. The bound is per peak, not for the total: the images summed over
//! all harmonics of the 40 Hz saw come to about −65 dB (the plan estimates the worst single
//! image at −88 dB).

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;
    use std::sync::OnceLock;

    use bandtable::{
        AdsrConfig, Curve, EventKind, FmConfig, Kernel, NoteKey, PRESETS, PatchId, SlotConfig, Source, Synth, SynthConfig,
        SynthEvent, Target, UnisonConfig, VoiceConfig, VoiceMode, WaveFamily,
    };
    use rustfft::FftPlanner;
    use rustfft::num_complex::Complex;

    const RATE: f32 = 48_000.0;
    /// Samples skipped so the envelope has settled.
    const SETTLE: usize = 4_800;
    const LENGTH: usize = 32_768;
    /// Bins around a harmonic that belong to it (the window's main lobe is ±4 bins).
    const GUARD_BINS: f64 = 8.0;
    const REQUIRED_DB: f64 = -80.0;

    fn real(value: usize) -> f64 {
        f64::from(u32::try_from(value).unwrap())
    }

    /// A flat, full-level tone of one fixed shape (`morph`: 2 square, 3 saw).
    fn steady_voice(morph: f32) -> VoiceConfig {
        let flat = AdsrConfig {
            curve: Curve::Linear,
            attack_seconds: 0.001,
            decay_seconds: 0.001,
            sustain: 1.0,
            release_seconds: 0.005,
        };
        VoiceConfig {
            morph,
            ..VoiceConfig::plain(flat)
        }
    }

    fn render_tone(frequency_hz: f32, voice: &VoiceConfig, kernel: Kernel) -> Vec<f32> {
        let config = SynthConfig {
            voices: 1,
            queue_capacity: 4,
            // Below the limiter's threshold, so it never turns the tone down: what is measured is
            // the oscillator alone.
            master_gain: 0.5,
            voice: *voice,
            kernel,
            ..SynthConfig::default()
        };
        let mut synth = Synth::new(config, RATE).unwrap();
        // A wave family the voice asks for is sounding from the first sample.
        synth.finish_builds();
        synth
            .schedule(SynthEvent {
                frame: 0,
                kind: EventKind::NoteOn {
                    key: NoteKey(1),
                    frequency_hz,
                    velocity: 1.0,
                    patch: PatchId::FIRST,
                },
            })
            .unwrap();
        // The left channel; with the patch centred the right is identical.
        let mut out = vec![0.0_f32; SETTLE + LENGTH];
        let mut right = vec![0.0_f32; SETTLE + LENGTH];
        synth.render(&mut out, &mut right);
        out.split_off(SETTLE)
    }

    /// The 4-term Blackman–Harris window over `LENGTH` samples, computed once for every spectrum.
    fn window() -> &'static [f64] {
        static WINDOW: OnceLock<Vec<f64>> = OnceLock::new();
        WINDOW.get_or_init(|| {
            (0..LENGTH)
                .map(|index| {
                    let x = 2.0 * PI * real(index) / real(LENGTH);
                    [(0.358_75, 0.0), (-0.488_29, 1.0), (0.141_28, 2.0), (-0.011_68, 3.0)]
                        .iter()
                        .map(|(coefficient, order)| coefficient * (order * x).cos())
                        .sum::<f64>()
                })
                .collect()
        })
    }

    /// Magnitudes of bins `0..LENGTH / 2` of the Blackman–Harris-windowed signal (`LENGTH` samples).
    fn spectrum(samples: &[f32]) -> Vec<f64> {
        assert_eq!(samples.len(), LENGTH);
        let mut buffer: Vec<Complex<f64>> = samples
            .iter()
            .zip(window())
            .map(|(sample, window)| Complex::new(f64::from(*sample) * window, 0.0))
            .collect();
        FftPlanner::<f64>::new().plan_fft_forward(buffer.len()).process(&mut buffer);
        buffer.iter().take(samples.len().div_euclid(2)).map(|c| c.norm()).collect()
    }

    /// The loudest peak that is not within the guard of a harmonic of any of `frequencies_hz`
    /// (the pitches of a note's copies): its level in dB relative to the loudest harmonic (the
    /// fundamental for most sounds, but a hard-synced saw or a high tilt has stronger ones), and
    /// its frequency in hertz.
    fn worst_alias_db(magnitudes: &[f64], frequencies_hz: &[f64]) -> (f64, f64) {
        let bins_per_hz = real(LENGTH) / f64::from(RATE);
        let is_harmonic = |index: usize| {
            let bin = real(index);
            frequencies_hz.iter().any(|hz| {
                let harmonic = (bin / (hz * bins_per_hz)).round();
                harmonic >= 1.0 && (harmonic * hz).mul_add(-bins_per_hz, bin).abs() <= GUARD_BINS
            })
        };
        let loudest = magnitudes
            .iter()
            .enumerate()
            .filter(|(index, _)| is_harmonic(*index))
            .map(|(_, magnitude)| *magnitude)
            .fold(0.0_f64, f64::max);
        let (worst_bin, worst) = magnitudes
            .iter()
            .enumerate()
            .skip(3)
            .filter(|(index, _)| !is_harmonic(*index))
            .map(|(index, magnitude)| (index, *magnitude))
            .fold((0, 0.0_f64), |best, next| if next.1 > best.1 { next } else { best });
        (20.0 * (worst / loudest).log10(), real(worst_bin) / bins_per_hz)
    }

    /// Checks the tone under every summation kernel (plans/archive/player.md, P.13): the output Nyquist
    /// limit holds for each. `frequencies_hz` are the pitches the voice sounds.
    fn check_voice(frequency_hz: f32, voice: &VoiceConfig, frequencies_hz: &[f64]) {
        for kernel in Kernel::ALL {
            let samples = render_tone(frequency_hz, voice, kernel);
            let (worst, at_hz) = worst_alias_db(&spectrum(&samples), frequencies_hz);
            // NaN is a render with no harmonic and no alias at all: a hard sync at a ratio of 8 on a
            // 5 kHz note has partials only at multiples of 40 kHz, above Nyquist, so it is silent.
            assert!(
                worst.is_nan() || worst < REQUIRED_DB,
                "{kernel:?}, {frequency_hz} Hz, {voice:?}: worst non-harmonic peak {worst:.1} dB at {at_hz:.0} Hz"
            );
        }
    }

    fn check(frequency_hz: f32, morph: f32) {
        check_voice(frequency_hz, &steady_voice(morph), &[f64::from(frequency_hz)]);
    }

    /// A square (`morph` 2) played as a pulse of `width`.
    fn check_pulse(frequency_hz: f32, width: f32) {
        let voice = VoiceConfig {
            pulse_width: width,
            ..steady_voice(2.0)
        };
        check_voice(frequency_hz, &voice, &[f64::from(frequency_hz)]);
    }

    /// A saw with `copies` copies detuned by up to `detune_cents`: every peak is a harmonic of
    /// some copy.
    fn check_unison(frequency_hz: f32, copies: u8, detune_cents: f32) {
        let voice = VoiceConfig {
            unison: UnisonConfig {
                copies,
                detune_cents,
                spread: 0.5,
            },
            ..steady_voice(3.0)
        };
        check_voice(frequency_hz, &voice, &unison_pitches(frequency_hz, copies, detune_cents));
    }

    /// The pitches of `copies` copies (at least two) of a note, the outer ones `detune_cents` from it.
    fn unison_pitches(frequency_hz: f32, copies: u8, detune_cents: f32) -> Vec<f64> {
        let last = f64::from(copies.saturating_sub(1));
        (0..copies)
            .map(|index| {
                let position = (2.0 * f64::from(index) / last) - 1.0;
                f64::from(frequency_hz) * (position * f64::from(detune_cents) / 1200.0).exp2()
            })
            .collect()
    }

    #[test]
    fn a_5_khz_square_has_no_alias_energy() {
        check(5_000.0, 2.0);
    }

    #[test]
    fn a_40_hz_saw_has_no_alias_energy() {
        check(40.0, 3.0);
    }

    /// 40 Hz at 48 kHz has an exact period of 1,200 samples, so any alias also lands on a
    /// harmonic and the test above cannot see it. A detuned note has no such coincidence.
    #[test]
    fn a_detuned_40_hz_saw_has_no_alias_energy() {
        check(40.37, 3.0);
    }

    #[test]
    fn a_square_just_below_nyquist_has_no_alias_energy() {
        check(11_000.0, 2.0);
    }

    #[test]
    fn pulses_of_every_width_have_no_alias_energy() {
        for width in [0.05, 0.2, 0.35, 0.65, 0.8, 0.95] {
            check_pulse(5_000.0, width);
            check_pulse(40.37, width);
            check_pulse(11_000.0, width);
        }
    }

    /// A saw whose pitch a route raises by `amount` of 24 semitones, the velocity (1) being its
    /// source: it sounds at `frequency_hz` times two to the power of `amount * 2`, and every
    /// peak must be a harmonic of that.
    fn check_pitch_route(frequency_hz: f32, amount: f32) {
        let mut voice = steady_voice(3.0);
        // Slot 0 keeps the envelope on the level.
        voice.slots[1] = SlotConfig::new(Source::Velocity, amount, Target::Pitch);
        let sounding = f64::from(frequency_hz) * f64::from(amount * 2.0).exp2();
        check_voice(frequency_hz, &voice, &[sounding]);
    }

    #[test]
    fn a_pitch_route_never_pushes_a_harmonic_past_nyquist() {
        check_pitch_route(3_013.7, 0.5);
        check_pitch_route(400.3, 1.0);
        check_pitch_route(9_001.3, 0.25);
        check_pitch_route(40.37, 1.0);
        check_pitch_route(5_001.3, -0.5);
    }

    #[test]
    fn a_unison_has_no_alias_energy_at_any_detune() {
        check_unison(220.37, 3, 50.0);
        check_unison(5_000.0, 7, 25.0);
        check_unison(40.37, 2, 10.0);
    }

    /// An FM pair alone (`fm_level` 1) with this ratio and index. Its partials lie at the carrier plus
    /// or minus whole multiples of the modulator, so for a ratio of `numerator / denominator` they are
    /// all multiples of the carrier over the denominator.
    fn check_fm(frequency_hz: f32, (ratio, denominator): (f32, f32), index: f32) {
        let voice = VoiceConfig {
            fm: FmConfig {
                level: 1.0,
                ratio,
                index,
            },
            ..steady_voice(0.0)
        };
        // The carrier is listed too: the level is measured against the loudest of the pitches.
        check_voice(
            frequency_hz,
            &voice,
            &[f64::from(frequency_hz / denominator), f64::from(frequency_hz)],
        );
    }

    #[test]
    fn fm_has_no_alias_energy_at_any_pitch_ratio_or_index() {
        // Low notes keep their whole index; the high ones are capped, and the highest has none to cap.
        for (frequency_hz, ratio, index) in [
            (220.37, (1.0, 1.0), 5.0),
            (220.37, (3.0, 1.0), 10.0),
            (1_000.3, (2.0, 1.0), 8.0),
            (440.3, (0.5, 2.0), 6.0),
            (2_000.3, (1.5, 2.0), 6.0),
            (3_000.3, (3.5, 2.0), 9.0),
            (5_000.3, (1.0, 1.0), 10.0),
            (9_001.3, (2.0, 1.0), 10.0),
            (11_000.3, (1.0, 1.0), 10.0),
        ] {
            check_fm(frequency_hz, ratio, index);
        }
    }

    /// A legato note that glides from 2 kHz up to `target_hz`, a saw: once it has arrived its table
    /// must be the one for the pitch it reached, not the one for the note that started the voice.
    fn check_legato_glide(target_hz: f32) {
        let mut voice = steady_voice(3.0);
        voice.mode = VoiceMode::Legato;
        voice.glide_seconds = 0.01;
        let mut synth = Synth::new(
            SynthConfig {
                voices: 1,
                queue_capacity: 8,
                master_gain: 0.5,
                voice,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap();
        for (frame, key, frequency_hz) in [(0, 1, 2_000.0), (2_000, 2, target_hz)] {
            synth
                .schedule(SynthEvent {
                    frame,
                    kind: EventKind::NoteOn {
                        key: NoteKey(key),
                        frequency_hz,
                        velocity: 1.0,
                        patch: PatchId::FIRST,
                    },
                })
                .unwrap();
        }
        let length = 2_000 + SETTLE + LENGTH;
        let (mut left, mut right) = (vec![0.0_f32; length], vec![0.0_f32; length]);
        synth.render(&mut left, &mut right);
        let samples = left.split_off(2_000 + SETTLE);
        let (worst, at_hz) = worst_alias_db(&spectrum(&samples), &[f64::from(target_hz)]);
        assert!(
            worst < REQUIRED_DB,
            "glide to {target_hz} Hz: worst non-harmonic peak {worst:.1} dB at {at_hz:.0} Hz"
        );
    }

    #[test]
    fn a_legato_glide_has_no_alias_energy_once_it_has_arrived() {
        check_legato_glide(11_000.3);
        check_legato_glide(5_001.7);
        check_legato_glide(700.9);
    }

    /// A frame of a wave family, held steady: every partial must be a harmonic of the note.
    fn check_family(frequency_hz: f32, family: WaveFamily, morph: f32) {
        let voice = VoiceConfig {
            morph,
            family,
            ..steady_voice(morph)
        };
        check_voice(frequency_hz, &voice, &[f64::from(frequency_hz)]);
    }

    /// The ends and a position between two frames, from the bass to just under Nyquist. One test
    /// per family, so the harness runs them in parallel.
    fn check_family_everywhere(family: WaveFamily) {
        for morph in [1.3, 3.0] {
            for frequency_hz in [40.37, 5_000.0, 11_000.3] {
                check_family(frequency_hz, family, morph);
            }
        }
    }

    #[test]
    fn the_sync_family_has_no_alias_energy_at_any_pitch_or_position() {
        check_family_everywhere(WaveFamily::Sync);
    }

    #[test]
    fn the_formant_family_has_no_alias_energy_at_any_pitch_or_position() {
        check_family_everywhere(WaveFamily::Formant);
    }

    #[test]
    fn the_tilt_family_has_no_alias_energy_at_any_pitch_or_position() {
        check_family_everywhere(WaveFamily::Tilt);
    }

    /// The three tests above cover every extra family; a new one fails here until it has its own.
    #[test]
    fn every_extra_family_has_an_alias_test() {
        assert!(matches!(
            WaveFamily::EXTRA,
            [WaveFamily::Sync, WaveFamily::Formant, WaveFamily::Tilt]
        ));
    }

    /// A preset held still: its envelopes at full sustain from the first millisecond, its LFOs and
    /// drift off. Its routes then add fixed offsets, so every partial is a harmonic of a copy.
    fn held_still(preset: &VoiceConfig) -> VoiceConfig {
        let mut voice = *preset;
        for envelope in &mut voice.envelopes {
            envelope.adsr = AdsrConfig {
                attack_seconds: 0.001,
                decay_seconds: 0.001,
                sustain: 1.0,
                ..envelope.adsr
            };
        }
        for lfo in &mut voice.lfos {
            lfo.on = false;
        }
        voice.drift = 0.0;
        voice
    }

    /// The pad named `name` (plans/archive/synth-polish.md, P.5), held still, at each of `pitches`: the sync
    /// and formant families, FM and the unison copies together. One test per pad, so the harness runs
    /// them in parallel.
    fn check_pad(name: &str, pitches: &[f32]) {
        let preset = PRESETS.iter().find(|preset| preset.name == name).unwrap();
        let voice = held_still(&preset.voice);
        for frequency_hz in pitches {
            let mut sounding = unison_pitches(*frequency_hz, voice.unison.copies, voice.unison.detune_cents);
            // The FM pair is not copied: it plays at the note's own pitch.
            sounding.push(f64::from(*frequency_hz));
            check_voice(*frequency_hz, &voice, &sounding);
        }
    }

    /// C2, where interpolation images would show, and C8, the top of the piano, where aliases would.
    const BASS_AND_TOP: [f32; 2] = [65.41, 4_186.0];

    #[test]
    fn the_warm_pad_has_no_alias_energy() {
        check_pad("Warm pad", &BASS_AND_TOP);
    }

    /// At the top only: the family's own test covers its tables in the bass, and each render here
    /// builds the whole family.
    #[test]
    fn the_glass_pad_has_no_alias_energy() {
        check_pad("Glass pad", &[4_186.0]);
    }

    /// At the top only, as the Glass pad.
    #[test]
    fn the_choir_pad_has_no_alias_energy() {
        check_pad("Choir pad", &[4_186.0]);
    }

    #[test]
    fn the_soft_fm_pad_has_no_alias_energy() {
        check_pad("Soft FM pad", &BASS_AND_TOP);
    }

    /// A saw at 11.9 kHz has its second harmonic at 23.8 kHz, under Nyquist, but the copy 50
    /// cents up has it at 24.5 kHz: the table must be the one for the highest copy.
    #[test]
    fn the_table_follows_the_highest_copy_near_nyquist() {
        check_unison(11_900.0, 3, 50.0);
        check_unison(11_900.0, 2, 50.0);
    }
}
