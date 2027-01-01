//! The tool `show_page`, which brings a page to the user.

use riggy_domain::agent::{Page, PageReason};
use riggy_domain::language::Language;
use riggy_domain::messages::Answer;
use serde_json::{Value, json};

use super::Browsing;
use crate::mcp::{Effect, annotations, codes, failed, language, text};

impl<'a> Browsing<'a> {
    pub(super) fn show_page(&self, arguments: &Value) -> Value {
        let page = match page(arguments, &(self.settings)().speech.languages) {
            Ok(page) => page,
            Err(reason) => return failed(format!("{reason} The page is not open.")),
        };
        let needs_user = page.reason.needs_user();
        let answer = self.agent.events.shows(&self.agent.caller(), page);
        let told = match answer {
            Ok(Answer::Delivered) => "The page is open and the user has been told.".to_owned(),
            Ok(Answer::NotDelivered(_)) => {
                "The page is open, but the user has not been told. Tell them in your message."
                    .to_owned()
            }
            Err(reason) => {
                return failed(format!(
                    "The page is not open: {reason}. Give the user its address in your message."
                ));
            }
        };
        text(if needs_user {
            format!("{told} End your turn now and go on when the user says that they are done.")
        } else {
            told
        })
    }
}

pub(super) fn show_page_tool(languages: &[Language]) -> Value {
    json!({
        "name": "show_page",
        "description": "Open a page in the agent browser for the user and tell them why. Only if you cannot go on without them, or if they asked to see it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "Address of the page, with http:// or https://." },
                "reason": { "type": "string", "enum": PageReason::ALL.map(PageReason::name), "description": "sign_in: the user has to sign in. check: the page wants a proof that a human is there. result: the user asked for this page." },
                "text": { "type": "string", "description": "One short sentence for the user, which is read aloud: what the page is and what to do there. No Markdown, no address." },
                "language": { "type": "string", "enum": codes(languages), "description": "Language of the text." },
            },
            "required": ["url", "reason", "text", "language"],
        },
        "annotations": annotations(Effect::Pages),
    })
}

/// The page in the arguments of the tool, or what is wrong with them.
fn page(arguments: &Value, languages: &[Language]) -> Result<Page, String> {
    let argument = |name: &str| arguments[name].as_str().unwrap_or_default().trim();
    let url = argument("url");
    let is_web = ["http://", "https://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    // Local files and the browser's own pages are nothing an agent should open for the user.
    if !is_web || url.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err(format!("Error: {url:?} is no address of a web page."));
    }
    let text = argument("text");
    if text.is_empty() {
        return Err("Error: the text is empty.".into());
    }
    Ok(Page {
        url: url.into(),
        reason: argument("reason")
            .parse()
            .map_err(|err| format!("Error: {err}."))?,
        text: text.into(),
        language: language(arguments, languages)?,
    })
}
