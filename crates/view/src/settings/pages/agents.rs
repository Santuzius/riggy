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
        "Report right away",
        "After each of your messages the agent first says what it is going to do, so Riggy shows at once that it works. Small models may have trouble with it",
        |s| &mut s.agents.report_at_once,
    );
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
