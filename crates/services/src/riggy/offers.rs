//! What the settings window offers: the browser for agents, skills, VPNs and everything that can be downloaded.

use riggy_domain::agent_browser::{self, BrowserChange};
use riggy_domain::messages::{Event, Offer};
use riggy_domain::settings::Settings;
use riggy_domain::skills::Skill;

use super::Riggy;

impl Riggy {
    /// Whether there is a browser for the agents that the user can look at.
    pub fn has_browser(&self) -> bool {
        let offer = self.offer.lock().unwrap();
        let in_use = offer.browser.as_ref().and_then(|choices| choices.in_use());
        in_use.is_some_and(|key| key != agent_browser::NONE)
    }

    /// Finds out what there is to choose about the agents' browser, which takes a moment.
    pub fn look_for_browsers(&self) {
        let choices = self.browser.choices(&self.settings().browser).ok();
        self.change_offer(|offer| offer.browser = choices);
    }

    /// Changes something about the agents' browser.
    pub fn change_browser(&self, change: &BrowserChange) {
        if let Err(reason) = self.browser.change(&self.settings().browser, change) {
            self.complain(reason);
            // Whoever wanted it shows it already.
            let offer = self.offer.lock().unwrap().clone();
            self.audience.tell(&Event::Offer(Box::new(offer)));
        }
        self.look_for_browsers();
    }

    /// Brings the agents' browser to the front, which takes seconds if it does not run.
    pub fn show_browser(&self) {
        if let Err(reason) = self.open_browser(None) {
            self.complain(format!("The agent browser does not open: {reason}"));
        }
    }

    pub fn open_browser(&self, url: Option<&str>) -> Result<(), String> {
        self.browser.show(&self.settings().browser, url)
    }

    /// Tells the audience what has changed since it was told last without the user doing anything in Riggy.
    pub fn look_around(&self) {
        let Settings {
            speech,
            search,
            reading,
            servers,
            ..
        } = self.settings();
        if (servers.searching || search.in_browser) && search.updates {
            self.search.keep_new();
        }
        if servers.browsing && reading.updates {
            self.plugins.keep_new();
        }
        if servers.browsing && reading.browser_updates {
            self.reader.keep_new();
        }
        self.change_offer(|offer| {
            offer.server = self.server.state();
            offer.voices = self.server.voices();
            offer.voice_files = self.download.files(&speech);
            offer.search = self.search.state();
            offer.plugins = self.plugins.state();
            offer.reader = self.reader.state();
            offer.agents = self.agents.installed();
            offer.wakes_codex = self.agents.is_codex_held(&offer.servers.holding_codex());
        });
        let settings = self.settings.lock().unwrap();
        self.keep_search_page(&settings);
        self.keep_vpns(&settings);
        self.browser.keep_vpn(&settings.vpn);
    }

    /// Opens or closes the page on which the user can search. The settings stay locked, so that an older choice cannot win.
    pub(super) fn keep_search_page(&self, settings: &Settings) {
        let state = self.search_page.keep(settings.search.page());
        self.change_offer(|offer| offer.search_page = state);
    }

    /// Lets the connections to VPNs end that the user has taken out, and tells what is wrong with the others.
    pub(super) fn keep_vpns(&self, settings: &Settings) {
        let files = settings.vpn.files();
        let faults = self.vpns.keep(&files);
        let faults = files.iter().zip(faults);
        let faults = faults.filter_map(|(&file, fault)| Some((file.to_owned(), fault?)));
        let faults = faults.collect();
        self.change_offer(|offer| offer.vpn_faults = faults);
    }

    /// The user's skills as they are now.
    pub fn skills(&self) -> Vec<Skill> {
        self.agent_files.skills(self.settings().skills.folder())
    }

    pub(super) fn change_offer(&self, change: impl FnOnce(&mut Offer)) {
        let mut offer = self.offer.lock().unwrap();
        let told = offer.clone();
        change(&mut offer);
        if *offer != told {
            self.audience.tell(&Event::Offer(Box::new(offer.clone())));
        }
    }

    /// Gets the voice model that the settings name.
    pub fn download_voice(&self) {
        self.download.start(&self.settings().speech);
        self.look_around();
    }

    pub fn stop_download(&self) {
        self.download.stop();
        self.look_around();
    }

    /// Gets the newest version of the program that asks the search engines.
    pub fn update_search(&self) {
        self.search.start();
        self.look_around();
    }

    pub fn stop_search_update(&self) {
        self.search.stop();
        self.look_around();
    }

    /// Gets the newest plugins for websites.
    pub fn update_plugins(&self) {
        self.plugins.start();
        self.look_around();
    }

    pub fn stop_plugins_update(&self) {
        self.plugins.stop();
        self.look_around();
    }

    /// Gets the newest version of the browser that reads pages.
    pub fn update_reader(&self) {
        self.reader.start();
        self.look_around();
    }

    pub fn stop_reader_update(&self) {
        self.reader.stop();
        self.look_around();
    }
}
