//! What the tests of the MCP servers share.

use std::io::{BufReader, PipeReader, PipeWriter};
use std::time::Duration;

use riggy_domain::agent::{AgentState, Message, Page, Said};
use riggy_domain::messages::Answer;

use super::*;

/// As many characters of the instructions Codex 0.179 shows its model before the model has loaded a tool of the server.
pub const SEEN_AT_FIRST: usize = 246;

/// What the agent gets for `lines` from `serve`. Its input ends once all requests are answered; `one_by_one`, each line waits for the answers to the earlier ones.
pub fn conversation(
    lines: &[Value],
    one_by_one: bool,
    serve: impl FnOnce(BufReader<PipeReader>, PipeWriter),
) -> Vec<Value> {
    let (input, mut requests) = io::pipe().unwrap();
    let (answers, output) = io::pipe().unwrap();
    std::thread::scope(|scope| {
        let agent = scope.spawn(move || {
            let mut answers = BufReader::new(answers).lines();
            let (mut replies, mut open) = (Vec::new(), 0);
            for (number, line) in lines.iter().enumerate() {
                writeln!(requests, "{line}").unwrap();
                open += usize::from(line.get("id").is_some());
                while open > 0 && (one_by_one || number == lines.len() - 1) {
                    let reply = answers.next().unwrap().unwrap();
                    let reply: Value = serde_json::from_str(&reply).unwrap();
                    open -= usize::from(reply.get("id").is_some());
                    replies.push(reply);
                }
            }
            replies
        });
        serve(BufReader::new(input), output);
        agent.join().unwrap()
    })
}

/// Delivers everything, shows every page but broken ones, and keeps what the agents say.
#[derive(Default)]
pub struct FakeEvents {
    /// With the names of the agents.
    pub spoken: Mutex<Vec<(String, Message)>>,
    pub left: Mutex<Vec<AgentId>>,
    pub helped: Mutex<Vec<(AgentState, String)>>,
    /// The employer, the employee and the task.
    pub given: Mutex<Vec<[String; 3]>>,
}

impl AgentEvents for FakeEvents {
    fn spoke(&self, agent: &Caller, message: Message) -> Answer {
        let mut spoken = self.spoken.lock().unwrap();
        spoken.push((agent.name.clone(), message));
        Answer::Delivered
    }

    fn shows(&self, _: &Caller, page: Page) -> Result<Answer, String> {
        if page.url.contains("broken") {
            Err("no".into())
        } else {
            Ok(Answer::Delivered)
        }
    }

    fn last_said(&self, _: &Caller) -> Option<Said> {
        let helped = self.helped.lock().unwrap();
        helped.last().map(|(state, _)| Said {
            state: *state,
            ago: Duration::ZERO,
        })
    }

    fn helps(&self, _: &Caller, state: AgentState, text: String) {
        self.helped.lock().unwrap().push((state, text));
    }

    fn gave(&self, agent: &Caller, employee: &str, task: &str) {
        let given = [&agent.name, employee, task].map(Into::into);
        self.given.lock().unwrap().push(given);
    }

    fn left(&self, agent: AgentId) {
        self.left.lock().unwrap().push(agent);
    }
}
