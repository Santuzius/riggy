use super::*;
use crate::history::Keeping;
use crate::screens::Scheme;
use crate::speech::VoiceEffect;

#[test]
fn each_effect_is_played_with_its_own_strength_and_noise() {
    let mut speech = VoiceSettings::default();
    assert_eq!(speech.delivery().noise, 0.0);
    speech.effect = VoiceEffect::RadioStrong;
    *speech.noise.of(VoiceEffect::Radio).unwrap() = 0.5;
    assert_eq!(speech.delivery().noise, 0.5);
    *speech.strength.of(VoiceEffect::Hologram).unwrap() = 0.6;
    assert_eq!(speech.delivery().strength, 1.0);
    speech.effect = VoiceEffect::Hologram;
    assert_eq!(speech.delivery().strength, 0.6);
    assert_eq!(speech.delivery().noise, 0.0);
}

#[test]
fn changes_hold_only_what_was_touched() {
    let before = Settings::default();
    let mut now = before.clone();
    now.speech.voice.tempo = 2.0;
    now.view.shown = View::Off;
    let changes = now.changes_since(&before);
    assert_eq!(changes.len(), 2);
    // Somebody else has changed another part meanwhile.
    let mut present = before.clone();
    present.view.click_through = !before.view.click_through;
    for change in changes {
        change.apply(&mut present);
    }
    assert_eq!(present.speech.voice.tempo, 2.0);
    assert_eq!(present.view.shown, View::Off);
    assert_ne!(present.view.click_through, before.view.click_through);
    assert_eq!(now.changes_since(&now), []);
}

#[test]
fn every_part_of_the_settings_can_be_changed() {
    let before = Settings::default();
    let changed: [fn(&mut Settings); 15] = [
        |s| s.set_up = !s.set_up,
        |s| s.speech.on = !s.speech.on,
        |s| {
            s.agent_voices
                .insert(AgentProgram::ALL[0], VoiceSettings::default());
        },
        |s| s.servers.searching = !s.servers.searching,
        |s| s.agents.instructions = !s.agents.instructions,
        |s| s.messages.keep = Keeping::Day,
        |s| s.search.updates = !s.search.updates,
        |s| s.reading.pause += 1,
        |s| s.browser.use_browser_mcp = !s.browser.use_browser_mcp,
        |s| s.vpn.files.push("vpn.conf".into()),
        |s| {
            s.vpn
                .signed_in
                .insert("example.org".into(), "vpn.conf".into());
        },
        |s| s.view.click_through = !s.view.click_through,
        |s| s.view.shown = View::Off,
        |s| s.view.mascot.bubble_text += 1,
        |s| s.start.at_login = !s.start.at_login,
    ];
    for change in changed {
        let mut now = before.clone();
        change(&mut now);
        let mut present = before.clone();
        for change in now.changes_since(&before) {
            change.apply(&mut present);
        }
        assert_ne!(now, before);
        assert_eq!(present, now);
    }
}

#[test]
fn tray_visibility_belongs_to_one_riggy_and_the_settings_page_shows_them_all() {
    let first = AgentProgram::ClaudeCode;
    let codex = AgentProgram::Codex;
    let mut settings = Settings::default();
    Change::Shown(View::Off).apply(&mut settings);
    settings.view.show_for(codex, View::Mascot);
    assert_eq!(settings.view.shown_for(first), View::Off);
    assert_eq!(settings.view.shown_for(codex), View::Mascot);
    settings.view.show_for(first, View::Mascot);
    settings.view.show_for(codex, View::Off);
    assert_eq!(settings.view.shown_for(first), View::Mascot);
    assert_eq!(settings.view.shown_for(codex), View::Off);
    Change::Shown(View::Mascot).apply(&mut settings);
    assert!(
        AgentProgram::ALL
            .into_iter()
            .all(|agent| settings.view.shown_for(agent) == View::Mascot)
    );
}

#[test]
fn click_through_has_a_tray_override_and_the_settings_switch_sets_every_mascot() {
    let first = AgentProgram::ClaudeCode;
    let codex = AgentProgram::Codex;
    let mut settings = Settings::default();
    settings.view.toggle_click_through_for(first);
    assert!(!settings.view.click_through_for(first));
    assert!(settings.view.click_through_for(codex));
    Change::ClickThrough(false).apply(&mut settings);
    assert!(!settings.view.click_through_for(first));
    assert!(!settings.view.click_through_for(codex));
    assert!(settings.view.agent_click_through.is_empty());
}

#[test]
fn colours_follow_the_desktop_unless_the_user_has_chosen() {
    let (dark, light) = (Some(Scheme::Dark), Some(Scheme::Light));
    assert_eq!(Colours::System.scheme(light), Scheme::Light);
    assert_eq!(Colours::System.scheme(dark), Scheme::Dark);
    assert_eq!(Colours::System.scheme(None), Scheme::Dark);
    assert_eq!(Colours::Light.scheme(dark), Scheme::Light);
    assert_eq!(Colours::Dark.scheme(light), Scheme::Dark);
}

#[test]
fn bubbles_stand_in_for_a_missing_voice() {
    let mut speech = SpeechSettings::default();
    let shown = |speech: &SpeechSettings, server| {
        Bubbles::WithoutVoice.are_shown(speech.have_voice(&server))
    };
    assert!(!shown(&speech, ServerState::Ready));
    assert!(!shown(&speech, ServerState::Starting));
    assert!(shown(&speech, ServerState::Failed("no model".into())));
    speech.on = false;
    assert!(shown(&speech, ServerState::Off));
}

#[test]
fn agents_only_get_to_know_what_is_of_use() {
    let mut settings = Settings::fresh();
    settings.servers.searching = true;
    settings.servers.delegating = true;
    settings.agents.use_agent(AgentProgram::Codex, true);
    assert_eq!(settings.servers_to_enter(), [McpServer::Searching]);
    assert!(!settings.may_employ_codex());

    settings.agents.use_agent(AgentProgram::OpenCode, true);
    let both = [McpServer::Searching, McpServer::Delegating];
    assert_eq!(settings.servers_to_enter(), both);
    assert!(settings.may_employ_codex());
}
