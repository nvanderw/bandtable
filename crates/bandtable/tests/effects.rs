//! The chorus and the delay, through the whole synth: nothing sent means nothing changes, the
//! echoes land where the note value and the tempo say, a tempo event never makes a step, and a
//! muted patch sends nothing (plans/synth-sounds.md, S.4).

#[cfg(test)]
mod tests {
    use mt_synth::{
        AdsrConfig, Curve, EFFECT_PARAMS, EffectSettings, EventKind, NoteKey, PATCH_PARAMS, PatchId, Synth, SynthConfig,
        SynthEvent, VoiceConfig,
    };

    const RATE: f32 = 48_000.0;

    /// How well `echo`, shifted by `lag` samples, matches `dry`.
    fn correlation(dry: &[f32], echo: &[f32], lag: i64) -> f64 {
        let at = |index: usize| usize::try_from(i64::try_from(index).unwrap().saturating_add(lag)).ok();
        dry.iter()
            .enumerate()
            .map(|(index, sample)| {
                let shifted = at(index).and_then(|position| echo.get(position));
                f64::from(*sample) * f64::from(shifted.copied().unwrap_or(0.0))
            })
            .sum()
    }

    fn patch_id(key: &str) -> u32 {
        PATCH_PARAMS.iter().find(|spec| spec.key == key).unwrap().id
    }

    fn effect_id(key: &str) -> u32 {
        EFFECT_PARAMS.iter().find(|spec| spec.key == key).unwrap().id
    }

    /// A short, loud, steady-pitched click of a note: a sine with an instant attack.
    fn click_voice() -> VoiceConfig {
        let gate = AdsrConfig {
            curve: Curve::Linear,
            attack_seconds: 0.001,
            decay_seconds: 0.001,
            sustain: 1.0,
            release_seconds: 0.005,
        };
        VoiceConfig {
            morph: 0.0,
            morph_depth: 0.0,
            morph_envelope: gate,
            lfo_depth: 0.0,
            amplitude: gate,
            ..VoiceConfig::default()
        }
    }

    fn synth() -> Synth {
        Synth::new(
            SynthConfig {
                voices: 4,
                queue_capacity: 64,
                voice: click_voice(),
                master_gain: 0.2,
                ..SynthConfig::default()
            },
            RATE,
        )
        .unwrap()
    }

    fn on(frame: u64, key: u32, frequency_hz: f32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOn {
                key: NoteKey(key),
                frequency_hz,
                velocity: 1.0,
                patch: PatchId::FIRST,
            },
        }
    }

    fn off(frame: u64, key: u32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::NoteOff { key: NoteKey(key) },
        }
    }

    fn tempo(frame: u64, seconds_per_quarter: f32) -> SynthEvent {
        SynthEvent {
            frame,
            kind: EventKind::Tempo { seconds_per_quarter },
        }
    }

    /// Sends of the first patch, and the delay at a note value with no feedback, at full level.
    fn with_delay(synth: &mut Synth, note: f32, delay_send: f32, chorus_send: f32) {
        let patch = synth
            .patch(PatchId::FIRST)
            .with(patch_id("delay_send"), delay_send)
            .unwrap()
            .with(patch_id("chorus_send"), chorus_send)
            .unwrap();
        synth.set_patch(PatchId::FIRST, patch).unwrap();
        let effects = EffectSettings::default()
            .with(effect_id("delay_note"), note)
            .unwrap()
            .with(effect_id("delay_feedback"), 0.0)
            .unwrap()
            .with(effect_id("delay_tone"), 20_000.0)
            .unwrap()
            .with(effect_id("delay_level"), 1.0)
            .unwrap();
        synth.set_effects(effects).unwrap();
        synth.clear();
    }

    fn render(synth: &mut Synth, count: usize) -> Vec<f32> {
        let (mut left, mut right) = (vec![0.0; count], vec![0.0; count]);
        synth.render(&mut left, &mut right);
        left
    }

    fn bits(samples: &[f32]) -> Vec<u32> {
        samples.iter().map(|sample| sample.to_bits()).collect()
    }

    #[test]
    fn with_every_send_at_zero_the_output_is_the_same_bit_for_bit() {
        let play = |tweak: bool| {
            let mut synth = synth();
            if tweak {
                // Loud effect settings, but nothing is sent to them.
                with_delay(&mut synth, 8.0, 0.0, 0.0);
            }
            synth.schedule(on(100, 1, 440.0)).unwrap();
            synth.schedule(off(3000, 1)).unwrap();
            render(&mut synth, 40_000)
        };
        assert_eq!(bits(&play(false)), bits(&play(true)));
    }

    #[test]
    fn an_echo_lands_at_the_note_value_at_two_tempos_within_one_sample() {
        // 1/4 is note value 8; at 0.5 s a quarter it is 0.5 s, at 0.4 s a quarter 0.4 s.
        for (seconds_per_quarter, expected) in [(0.5_f32, 24_000_i64), (0.4, 19_200)] {
            let play = |sent: f32| {
                let mut synth = synth();
                with_delay(&mut synth, 8.0, sent, 0.0);
                synth.schedule(tempo(0, seconds_per_quarter)).unwrap();
                synth.schedule(on(200, 1, 1000.0)).unwrap();
                synth.schedule(off(260, 1)).unwrap();
                render(&mut synth, 60_000)
            };
            let dry = play(0.0);
            let wet = play(1.0);
            let echo: Vec<f32> = wet.iter().zip(&dry).map(|(with, without)| with - without).collect();
            let best = (expected - 40..=expected + 40)
                .max_by(|a, b| correlation(&dry, &echo, *a).total_cmp(&correlation(&dry, &echo, *b)))
                .unwrap();
            assert!(
                (best - expected).abs() <= 1,
                "tempo {seconds_per_quarter}: echo at {best}, wanted {expected}"
            );
            assert!(echo.iter().any(|sample| sample.abs() > 1e-3), "the echo is audible");
        }
    }

    #[test]
    fn a_tempo_event_never_makes_a_step() {
        let steadiest = |change: bool| {
            let mut synth = synth();
            with_delay(&mut synth, 8.0, 1.0, 0.0);
            synth.schedule(tempo(0, 0.5)).unwrap();
            synth.schedule(on(0, 1, 330.0)).unwrap();
            synth.schedule(off(150_000, 1)).unwrap();
            if change {
                synth.schedule(tempo(60_000, 0.3)).unwrap();
            }
            let out = render(&mut synth, 200_000);
            out.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0_f32, f32::max)
        };
        // The echoes of a held tone bend in pitch while the delay slides, never jump.
        assert!(
            steadiest(true) < steadiest(false) * 1.5,
            "{} vs {}",
            steadiest(true),
            steadiest(false)
        );
    }

    #[test]
    fn a_muted_patch_sends_nothing() {
        let mut synth = synth();
        with_delay(&mut synth, 8.0, 1.0, 1.0);
        let muted = synth.patch(PatchId::FIRST).with(patch_id("gain"), 0.0).unwrap();
        synth.set_patch(PatchId::FIRST, muted).unwrap();
        synth.clear();
        synth.schedule(on(0, 1, 440.0)).unwrap();
        synth.schedule(off(5000, 1)).unwrap();
        let out = render(&mut synth, 80_000);
        assert!(
            out.iter().all(|sample| *sample == 0.0),
            "a muted patch has no echo and no chorus"
        );
    }

    #[test]
    fn the_chorus_returns_a_widened_copy_only_when_something_is_sent() {
        let play = |chorus_send: f32| {
            let mut synth = synth();
            with_delay(&mut synth, 8.0, 0.0, chorus_send);
            synth.schedule(on(0, 1, 330.0)).unwrap();
            synth.schedule(off(20_000, 1)).unwrap();
            let (mut left, mut right) = (vec![0.0; 24_000], vec![0.0; 24_000]);
            synth.render(&mut left, &mut right);
            left.iter().zip(&right).map(|(l, r)| (l - r).abs()).fold(0.0_f32, f32::max)
        };
        assert!(play(0.0) < 1e-6, "the dry mix of a centred patch is mono");
        assert!(play(1.0) > 1e-3, "the chorus puts different things on the two sides");
    }
}
