//! Alias-spectrum tests (plans/phase-0.md, 0.9): render steady tones through the whole synth and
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

    use mt_synth::{
        AdsrConfig, EventKind, Kernel, NoteKey, PatchId, Synth, SynthConfig, SynthEvent,
        VoiceConfig,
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
            attack_seconds: 0.001,
            decay_seconds: 0.001,
            sustain: 1.0,
            release_seconds: 0.001,
        };
        VoiceConfig {
            morph,
            morph_depth: 0.0,
            morph_envelope: flat,
            lfo_depth: 0.0,
            amplitude: flat,
            ..VoiceConfig::default()
        }
    }

    fn render_tone(frequency_hz: f32, morph: f32, kernel: Kernel) -> Vec<f32> {
        let config = SynthConfig {
            voices: 1,
            queue_capacity: 4,
            // Below the limiter's threshold, so it never turns the tone down: what is measured is
            // the oscillator alone.
            master_gain: 0.5,
            voice: steady_voice(morph),
            kernel,
        };
        let mut synth = Synth::new(config, RATE);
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

    /// Magnitudes of bins `0..LENGTH / 2` of the Blackman–Harris-windowed signal.
    fn spectrum(samples: &[f32]) -> Vec<f64> {
        let size = real(samples.len());
        let mut buffer: Vec<Complex<f64>> = samples
            .iter()
            .enumerate()
            .map(|(index, sample)| {
                let x = 2.0 * PI * real(index) / size;
                let window = [
                    (0.358_75, 0.0),
                    (-0.488_29, 1.0),
                    (0.141_28, 2.0),
                    (-0.011_68, 3.0),
                ]
                .iter()
                .map(|(coefficient, order)| coefficient * (order * x).cos())
                .sum::<f64>();
                Complex::new(f64::from(*sample) * window, 0.0)
            })
            .collect();
        FftPlanner::<f64>::new()
            .plan_fft_forward(buffer.len())
            .process(&mut buffer);
        buffer
            .iter()
            .take(samples.len().div_euclid(2))
            .map(|c| c.norm())
            .collect()
    }

    /// The loudest peak that is not within the guard of a harmonic of `frequency_hz`: its level
    /// in dB relative to the fundamental, and its frequency in hertz.
    fn worst_alias_db(magnitudes: &[f64], frequency_hz: f64) -> (f64, f64) {
        let bins_per_hz = real(LENGTH) / f64::from(RATE);
        let fundamental_bin = frequency_hz * bins_per_hz;
        let near = |bin: f64, centre: f64| (bin - centre).abs() <= GUARD_BINS;
        let fundamental = magnitudes
            .iter()
            .enumerate()
            .filter(|(index, _)| near(real(*index), fundamental_bin))
            .map(|(_, magnitude)| *magnitude)
            .fold(0.0_f64, f64::max);
        let (worst_bin, worst) = magnitudes
            .iter()
            .enumerate()
            .skip(3)
            .filter(|(index, _)| {
                let bin = real(*index);
                let harmonic = (bin / fundamental_bin).round();
                harmonic < 1.0 || !near(bin, harmonic * fundamental_bin)
            })
            .map(|(index, magnitude)| (index, *magnitude))
            .fold(
                (0, 0.0_f64),
                |best, next| if next.1 > best.1 { next } else { best },
            );
        (
            20.0 * (worst / fundamental).log10(),
            real(worst_bin) / bins_per_hz,
        )
    }

    /// Checks the tone under every summation kernel (plans/player.md, P.13): the output Nyquist
    /// limit holds for each.
    fn check(frequency_hz: f32, morph: f32) {
        for kernel in Kernel::ALL {
            let samples = render_tone(frequency_hz, morph, kernel);
            let (worst, at_hz) = worst_alias_db(&spectrum(&samples), f64::from(frequency_hz));
            assert!(
                worst < REQUIRED_DB,
                "{kernel:?}, {frequency_hz} Hz, morph {morph}: worst non-harmonic peak {worst:.1} dB at {at_hz:.0} Hz"
            );
        }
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
}
