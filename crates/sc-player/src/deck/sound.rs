use sc_settings::Settings;

use super::Deck;

impl Deck {
    pub(crate) fn start(&mut self) {
        let engine = &self.kit.engine;
        let settings = &self.settings;
        engine.set_normalization(settings.normalize_volume);
        engine.set_skip_silence(settings.skip_silence);
        self.push_knobs();
    }

    pub(crate) fn on_settings(&mut self, settings: Settings) {
        let before = std::mem::replace(&mut self.settings, settings);
        let now = &self.settings;
        let engine = self.kit.engine.clone();
        if before.skip_silence != now.skip_silence {
            engine.set_skip_silence(now.skip_silence);
            if !now.skip_silence {
                self.kit.player.set_audible_from(0.0);
            }
        }
        if before.normalize_volume != now.normalize_volume {
            engine.set_normalization(now.normalize_volume);
            let live = self.current.as_ref().is_some_and(|current| !current.ended);
            if live {
                self.reload(engine.position());
            }
        }
    }
}
