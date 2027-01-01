//! The settings in use and what follows from a change.

use riggy_domain::messages::{Event, Servers};
use riggy_domain::settings::{Settings, View, VoiceModel, WordChange};

use super::Riggy;
use crate::sessions::Sessions;
use crate::sleep::Sleep;

impl Riggy {
    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// How agents start its MCP servers.
    pub fn servers(&self) -> Servers {
        self.offer.lock().unwrap().servers.clone()
    }

    /// Changes the settings, keeps them and acts on them.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        self.update(true, false, |settings, sleep, sessions| {
            let before = settings.clone();
            change(settings);
            Self::wake_on_settings(&before, settings, sleep, sessions);
        });
    }

    /// Takes over what the user has changed in the file. While it cannot be read, everything stays as it is.
    pub fn read_settings(&self) {
        self.update(false, false, |settings, sleep, sessions| {
            let Ok(read) = self.store.settings() else {
                return;
            };
            let known = std::mem::replace(&mut *self.stored.lock().unwrap(), read.clone());
            if read != known {
                let before = std::mem::replace(settings, read);
                Self::wake_on_settings(&before, settings, sleep, sessions);
            }
        });
    }

    /// Switching the common voice or view on wakes all only if nobody is awake.
    fn wake_on_settings(
        before: &Settings,
        settings: &Settings,
        sleep: &mut Sleep,
        sessions: &mut Sessions,
    ) {
        let speech_on = settings.speech.on && !before.speech.on;
        let view_on = settings.view.shown != View::Off && before.view.shown == View::Off;
        if (speech_on || view_on) && sleep.all_asleep(&sessions.existing()) {
            sleep.wake_all();
        }
        if view_on {
            sessions.stand_in();
        }
    }

    /// Changes the word list of the present voice model and keeps it.
    pub fn change_word(&self, change: &WordChange) {
        let model = self.settings().speech.model;
        if let Err(err) = self.store.change_word(model, change) {
            self.audience.tell(&Event::Trouble(err));
        }
        // Also after a mistake, so that nobody shows what was not kept.
        self.tell_words(model);
    }

    pub(super) fn tell_words(&self, model: VoiceModel) {
        self.audience.tell(&Event::Words(self.store.words(model)));
    }

    pub(super) fn keep(&self, settings: &Settings) {
        match self.store.keep(settings) {
            Ok(()) => *self.stored.lock().unwrap() = settings.clone(),
            Err(err) => self.complain(err),
        }
    }

    pub(super) fn settings_changed(&self, before: &Settings, settings: &Settings) {
        self.audience
            .tell(&Event::Settings(Box::new(settings.clone())));
        if settings.speech.model != before.speech.model {
            self.tell_words(settings.speech.model);
        }
        if settings.start.at_login != before.start.at_login
            && let Err(err) = self.autostart.set(settings.start.at_login)
        {
            self.complain(err);
        }
        if settings.search.page() != before.search.page() {
            self.keep_search_page(settings);
        }
        if settings.vpn.files != before.vpn.files {
            self.keep_vpns(settings);
        }
        if settings.vpn != before.vpn {
            self.browser.keep_vpn(&settings.vpn);
        }
    }
}
