//! What Riggy tells the agents.

use riggy_domain::settings::Compacting;

use crate::settings::rows::{Page, SharedDesk, label};

const COMPACTING: [(&str, Compacting); 3] = [
    ("No", Compacting::Off),
    ("Write it", Compacting::Suggest),
    ("Write and say it", Compacting::SuggestAloud),
];

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Instructions");
    page.switch(
        "How to speak",
        "When and how briefly to speak. Switch it off if you have written your own instructions",
        |s| &mut s.agents.instructions,
    );
    page.switch(
        "Speak while working",
        "The agent also says when its plan changes, when it waits and when it goes on. Its first and last message and its questions are always spoken. Switch it off if that is too much, or for small models",
        |s| &mut s.agents.speak_while_working,
    );
    page.only_while(|desk| desk.settings().agents.instructions);
    page.switch(
        "Suggest a thinking level",
        "The agent names another level when the kind of work changes",
        |s| &mut s.agents.suggest_thinking,
    );
    page.choice(
        "Good moments to compact",
        "When a step is finished and its context can be summarised without a loss",
        &COMPACTING,
        |s| &mut s.agents.compacting,
    );
    page.add(&label(
        "An agent reads its instructions when it starts, so a change counts for the next one.",
        "Hint",
    ));
    page
}
