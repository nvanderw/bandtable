//! The settings a voice plays with now, gliding toward its patch's over about
//! `SMOOTHING_SECONDS`, so a control never clicks (plans/archive/player.md, P.7).

use crate::voice_config::VoiceConfig;

/// The live values of the settings that glide.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Live {
    pub(crate) morph: f32,
    pub(crate) level: f32,
    pub(crate) filter_cutoff_hz: f32,
    pub(crate) filter_resonance: f32,
    pub(crate) pulse_width: f32,
    pub(crate) noise: f32,
    pub(crate) fm_level: f32,
    pub(crate) fm_ratio: f32,
    pub(crate) fm_index: f32,
    pub(crate) unison_detune_cents: f32,
    pub(crate) unison_spread: f32,
}

impl Live {
    /// The live values of a note that starts with `config`: only later changes glide.
    pub(crate) const fn at(config: &VoiceConfig) -> Self {
        Self {
            morph: config.morph,
            level: config.level,
            filter_cutoff_hz: config.filter.cutoff_hz,
            filter_resonance: config.filter.resonance,
            pulse_width: config.pulse_width,
            noise: config.noise,
            fm_level: config.fm.level,
            fm_ratio: config.fm.ratio,
            fm_index: config.fm.index,
            unison_detune_cents: config.unison.detune_cents,
            unison_spread: config.unison.spread,
        }
    }

    /// Moves every value `rate` of the way to `config`'s.
    pub(crate) fn glide(&mut self, config: &VoiceConfig, rate: f32) {
        self.morph += (config.morph - self.morph) * rate;
        self.level += (config.level - self.level) * rate;
        self.filter_cutoff_hz += (config.filter.cutoff_hz - self.filter_cutoff_hz) * rate;
        self.filter_resonance += (config.filter.resonance - self.filter_resonance) * rate;
        self.pulse_width += (config.pulse_width - self.pulse_width) * rate;
        self.noise += (config.noise - self.noise) * rate;
        self.fm_level += (config.fm.level - self.fm_level) * rate;
        self.fm_ratio += (config.fm.ratio - self.fm_ratio) * rate;
        self.fm_index += (config.fm.index - self.fm_index) * rate;
        self.unison_detune_cents += (config.unison.detune_cents - self.unison_detune_cents) * rate;
        self.unison_spread += (config.unison.spread - self.unison_spread) * rate;
    }
}
