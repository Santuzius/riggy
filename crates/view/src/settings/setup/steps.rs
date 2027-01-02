//! What the setup asks, step by step. What the user of a new Riggy does not need yet is only in the settings.

use godot::classes::{Button, ButtonGroup, HBoxContainer, Os};
use godot::obj::{Gd, NewAlloc, NewGd, Singleton};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::packs::{PackState, Present, Update};
use riggy_domain::settings::Settings;
use riggy_domain::speech::VoiceFiles;

use crate::settings::desk::Desk;
use crate::settings::pages::agent::{rules_switch, waiting_codex};
use crate::settings::pages::fetching::fetching;
use crate::settings::pages::servers::{browser, desktop, entering, search, teamwork};
use crate::settings::pages::{general, mascot, riggies, speech, whole};
use crate::settings::rows::{Page, SharedDesk, label};

const ZED: &str = "https://zed.dev/download";

pub struct Step {
    pub kind: Kind,
    pub title: &'static str,
    /// What the user reads first.
    pub text: &'static str,
    pub page: Page,
    /// Whether earlier choices leave something to ask here.
    pub is_wanted: fn(&Settings) -> bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Welcome,
    Riggies,
    Features,
    Mascots,
    Speech,
    Agents,
    End,
}

/// All steps in their order.
pub fn steps(desk: &SharedDesk) -> [Step; 7] {
    let step = |kind, title, text, build: fn(&mut Page)| {
        let mut page = Page::new(desk.clone());
        build(&mut page);
        Step {
            kind,
            title,
            text,
            page,
            is_wanted: |_| true,
        }
    };
    [
        step(
            Kind::Welcome,
            "Welcome to Riggy",
            "Riggy gives your AI agents new abilities: searching the web, using web pages and programs, working together and talking to you. You choose what you want; everything can be changed later.",
            welcome,
        ),
        step(
            Kind::Riggies,
            "Your Riggies",
            "Which agents do you work with? Each gets a Riggy of its own with a main colour, by which you know it. You can add others at any time.",
            used,
        ),
        step(
            Kind::Features,
            "Abilities",
            "What may your agents do with Riggy?",
            features,
        ),
        step(
            Kind::Mascots,
            "Mascots",
            "Your Riggies have come to say hello. Would you like to see them on your desktop? They show what your agents are doing, and you can read what they say. You can hide each of them at any time.",
            mascots,
        ),
        step(
            Kind::Speech,
            "Speech",
            "Your Riggies can also read aloud what your agents say.",
            voices,
        ),
        Step {
            is_wanted: |settings| !settings.servers_to_enter().is_empty(),
            ..step(
                Kind::Agents,
                "Connect your agents",
                "Your agents find what you have chosen once it is entered where they look for it.",
                agents,
            )
        },
        step(Kind::End, "Ready", "Your Riggies are set up.", end),
    ]
}

fn welcome(page: &mut Page) {
    page.group("Have you used Riggy before?");
    whole::import(page);
}

fn used(page: &mut Page) {
    page.group("Agents");
    riggies::switches(page);
}

fn features(page: &mut Page) {
    page.group("The web");
    search::switch(page);
    page.recommended();
    search::program(page);
    page.only_while(|desk| {
        desk.settings().servers.searching && desk.offer().search.present == Present::Missing
    });
    browser::switch(page);
    page.recommended();
    page.warning("In this browser, agents act with the accounts that you sign in to there.");
    browser::reader(page);
    page.only_while(|desk| {
        desk.settings().servers.browsing && desk.offer().reader.present == Present::Missing
    });

    page.group("Programs");
    desktop::switch(page);

    let are_several = |desk: &Desk| desk.settings().agents.are_several();
    page.group("Working together");
    page.group_while(are_several);
    teamwork::switch(page);
    page.recommended();
    let work_together = move |desk: &Desk| desk.settings().servers.delegating;
    teamwork::employer(page);
    page.only_while(work_together);
    page.switch_for(
        "Several at the same time",
        "The employer goes on while its employees work. Otherwise one agent works at a time, which is easier to follow",
        |settings| !settings.agents.linear,
        |settings, on| settings.agents.linear = !on,
    );
    page.recommended();
    page.only_while(work_together);
}

fn mascots(page: &mut Page) {
    page.group("On your desktop");
    let group = ButtonGroup::new_gd();
    let mut answer = |text, wants_mascots| -> Gd<Button> {
        let mut button = Button::new_alloc();
        button.set_text(text);
        button.set_theme_type_variation("AnswerButton");
        button.set_toggle_mode(true);
        button.set_button_group(&group);
        let desk = page.desk();
        button
            .signals()
            .pressed()
            .connect(move || desk.borrow_mut().answer(wants_mascots));
        let mut shown = button.clone();
        page.keep_fresh(move |desk| {
            shown.set_pressed_no_signal(desk.wants_mascots() == Some(wants_mascots));
        });
        button
    };
    let (yes, no) = (answer("Yes", true), answer("No", false));
    let mut answers = HBoxContainer::new_alloc();
    answers.add_child(&yes);
    answers.add_child(&no);
    page.row(
        "Show the Riggies",
        "They come as soon as your agents have something to say",
        &answers,
    );
    page.recommended();
    let are_wanted = |desk: &Desk| desk.wants_mascots() == Some(true);
    page.switch_for(
        "Move them with the mouse",
        "Drag a Riggy, turn it with the right button and resize it with the wheel. Otherwise clicks go to the window below it",
        |settings| !settings.view.click_through,
        |settings, on| settings.view.click_through = !on,
    );
    page.recommended();
    page.only_while(are_wanted);
    if mascot::light(page) {
        page.recommended();
        page.only_while(are_wanted);
    }
}

fn voices(page: &mut Page) {
    let is_on = |desk: &Desk| desk.settings().speech.on;
    page.group("The voice");
    page.switch_for(
        "Read aloud",
        "The voice is made on this computer, so nobody else gets the texts",
        |settings| settings.speech.on,
        |settings, on| {
            settings.speech.on = on;
            settings.let_speak_if_noticed();
        },
    );
    page.recommended();
    fetching(page, speech::files);
    page.only_while(is_on);

    for agent in AgentProgram::ALL {
        page.group(&format!("Voice of {}", agent.name()));
        page.group_while(move |desk| is_on(desk) && desk.settings().agents.used.contains(&agent));
        speech::voice(page, Some(agent));
        speech::sound(page, Some(agent));
    }

    page.group("Languages");
    page.group_while(is_on);
    speech::languages(page);
}

fn agents(page: &mut Page) {
    page.group("Zed");
    page.button(
        "All your agents in one place",
        "In this editor you have your agents, their conversations and your projects side by side",
        "Get Zed",
        || {
            Os::singleton().shell_open(ZED);
        },
    );
    page.recommended();

    page.group("Add Riggy to your agents");
    entering(page, Settings::servers_to_enter);

    page.group("Rules for your agents");
    page.group_while(|desk| {
        let mut used = desk.settings().agents.used.iter();
        used.any(|agent| agent.rules_file().is_some())
    });
    page.add(&label(
        "Each agent reads a file with your rules when it starts. Riggy can keep a section in it that tells the agent to use Riggy. The rest of the file stays yours.",
        "Hint",
    ));
    for agent in AgentProgram::ALL {
        if let Some(file) = agent.rules_file() {
            rules_switch(page, agent, agent.name(), file);
            page.recommended();
            page.only_while(move |desk| desk.settings().agents.used.contains(&agent));
        }
    }

    waiting_codex(page);
}

fn end(page: &mut Page) {
    let has_servers = |desk: &Desk| !desk.settings().servers_to_enter().is_empty();
    page.group("Start");
    general::at_login(page);
    page.recommended();

    page.group("What comes next");
    page.group_while(has_servers);
    page.add(&label(
        "Start your agents anew, so that they find Riggy.",
        "Name",
    ));
    page.add(&label(
        "Greet one of them: its Riggy comes, and goes when you say goodbye.",
        "Name",
    ));
    page.only_while(|desk| desk.settings().servers.speaking && desk.settings().start.with_greeting);
    page.add(&label(
        "What is still being downloaded arrives by itself, also after you have closed this window.",
        "Name",
    ));
    page.only_while(is_fetching);

    page.group("Later");
    page.add(&label(
        "The settings have more, such as the looks of the Riggies, search engines, the word list, skills and VPN. \"Set up again\" is there under \"General\".",
        "Name",
    ));
}

/// Whether a download is on its way.
fn is_fetching(desk: &Desk) -> bool {
    let offer = desk.offer();
    let is_coming = |state: &PackState| {
        matches!(
            state.update,
            Update::Asking | Update::Coming { .. } | Update::Trying
        )
    };
    is_coming(&offer.search)
        || is_coming(&offer.reader)
        || matches!(offer.voice_files, VoiceFiles::Coming { .. })
}
