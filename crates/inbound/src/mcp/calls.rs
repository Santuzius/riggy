//! Calls that take longer than an agent waits for them. They run on, and the agent gets the result when it calls again.

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::Scope;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{failed, text};

/// How long an agent waits for one call. Codex gives up [after 60 seconds](https://learn.chatgpt.com/docs/extend/mcp).
const PATIENCE: Duration = Duration::from_secs(50);
/// How long a result waits for the agent. After that the same call starts anew, since the page may have changed.
const KEPT: Duration = Duration::from_secs(5 * 60);

/// What a call returns, none if there is no such tool, and when it was ready.
type Outcome = (Option<Value>, Instant);

/// The calls of one agent.
pub struct Calls {
    patience: Duration,
    kept: Duration,
    /// The calls the agent does not wait for any more, by tool and arguments.
    left: Mutex<Vec<(String, Receiver<Outcome>)>>,
}

impl Default for Calls {
    fn default() -> Self {
        Self::new(PATIENCE, KEPT)
    }
}

impl Calls {
    fn new(patience: Duration, kept: Duration) -> Self {
        Self {
            patience,
            kept,
            left: Mutex::default(),
        }
    }

    /// The result of `call`, or of an earlier one with the same tool and arguments that was not ready in time. If this one is not either, the agent is asked to call again.
    pub fn result<'scope>(
        &self,
        scope: &'scope Scope<'scope, '_>,
        tool: &str,
        arguments: &Value,
        call: impl FnOnce() -> Option<Value> + Send + 'scope,
    ) -> Option<Value> {
        let until = Instant::now() + self.patience;
        let key = format!("{tool} {arguments}");
        while let Some(earlier) = self.earlier(&key) {
            match earlier.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok((_, ready)) if ready.elapsed() > self.kept => {}
                outcome => return self.told(tool, key, earlier, outcome),
            }
        }
        let (sender, running) = mpsc::channel();
        scope.spawn(move || {
            let result = call();
            let _ = sender.send((result, Instant::now()));
        });
        let outcome = running.recv_timeout(until.saturating_duration_since(Instant::now()));
        self.told(tool, key, running, outcome)
    }

    fn earlier(&self, key: &str) -> Option<Receiver<Outcome>> {
        let mut left = self.left.lock().unwrap();
        let place = left.iter().position(|(known, _)| known == key)?;
        Some(left.remove(place).1)
    }

    /// What the agent gets, now that it has waited for the call.
    fn told(
        &self,
        tool: &str,
        key: String,
        running: Receiver<Outcome>,
        outcome: Result<Outcome, RecvTimeoutError>,
    ) -> Option<Value> {
        match outcome {
            Ok((result, _)) => result,
            Err(RecvTimeoutError::Timeout) => {
                self.left.lock().unwrap().push((key, running));
                Some(text(format!(
                    "Not ready yet, but still being worked on. Call `{tool}` again with exactly the same arguments to get the result; this does not start it a second time."
                )))
            }
            Err(RecvTimeoutError::Disconnected) => {
                Some(failed("It has failed because of a fault in Riggy."))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use super::*;

    #[test]
    fn a_slow_call_goes_on_and_the_next_one_gets_its_result() {
        let calls = Calls::new(Duration::from_millis(50), KEPT);
        let starts = AtomicUsize::new(0);
        let (finish, finished) = mpsc::channel::<()>();
        let finished = Mutex::new(finished);
        std::thread::scope(|scope| {
            let read = |page: u32| {
                calls.result(scope, "read", &json!({ "page": page }), || {
                    starts.fetch_add(1, Ordering::Relaxed);
                    let _ = finished.lock().unwrap().recv();
                    Some(text("late"))
                })
            };
            let is_open = |result: Option<Value>| {
                let result = result.unwrap();
                assert!(result["isError"].is_null());
                let told = result["content"][0]["text"].as_str().unwrap().to_owned();
                told.starts_with("Not ready yet")
            };
            assert!(is_open(read(1)));
            assert!(is_open(read(1)));
            assert_eq!(starts.load(Ordering::Relaxed), 1);
            // Other arguments are another call.
            assert!(is_open(read(2)));
            assert_eq!(starts.load(Ordering::Relaxed), 2);
            drop(finish);
            assert_eq!(read(1), Some(text("late")));
            assert_eq!(read(2), Some(text("late")));
            assert_eq!(starts.load(Ordering::Relaxed), 2);
            // Its result was fetched, so it starts anew.
            assert_eq!(read(1), Some(text("late")));
            assert_eq!(starts.load(Ordering::Relaxed), 3);
        });
    }

    #[test]
    fn an_old_result_is_not_given_out() {
        let calls = Calls::new(Duration::from_millis(50), Duration::ZERO);
        std::thread::scope(|scope| {
            let read = |result: &'static str, time: u64| {
                calls.result(scope, "read", &Value::Null, move || {
                    std::thread::sleep(Duration::from_millis(time));
                    Some(text(result))
                })
            };
            assert_ne!(read("old", 80), Some(text("old")));
            std::thread::sleep(Duration::from_millis(60));
            assert_eq!(read("new", 0), Some(text("new")));
        });
    }
}
