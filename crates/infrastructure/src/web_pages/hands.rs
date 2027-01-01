//! An agent's hands in the agent browser: its tabs, in which it does one step after the other. They click and type over DevTools, which reach a window also while it is minimised, and never touch the user's pointer, keyboard or other tabs.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use riggy_domain::clicking::{Awaited, Course, Gain, Place, Step};
use riggy_domain::outline::{Changes, Outline};
use riggy_domain::ports::Hands;
use riggy_domain::settings::BrowserSettings;
use serde_json::json;

use super::AgentBrowser;
use super::devtools::DevTools;
use super::sheet::Sheet;
use super::tab::{Tab, text};
use crate::window_manager::Backstage;

/// How long something that is waited for may take to come.
const AWAITED: Duration = Duration::from_secs(30);
/// How long a page may take to answer.
const LOAD: Duration = Duration::from_secs(40);
/// How long a page may go on loading after it has answered.
const SETTLE: Duration = Duration::from_secs(8);
/// How long the browser may take to draw a picture.
const PICTURE: Duration = Duration::from_secs(6);
const PATIENCE: Duration = Duration::from_secs(10);

/// Says why an address cannot be opened in the agent browser as it runs now.
type CheckAddress = dyn Fn(&str) -> Result<(), String> + Send + Sync;

/// What all agents' hands have in common.
#[derive(Clone)]
pub struct HandsInBrowser {
    agent_browser: Arc<AgentBrowser>,
    check_address: Arc<CheckAddress>,
    backstage: Backstage,
    is_check: fn(&str) -> bool,
}

impl HandsInBrowser {
    /// `is_check` tells by the title of a page whether it asks for a proof of a human.
    pub fn new(
        agent_browser: AgentBrowser,
        check_address: impl Fn(&str) -> Result<(), String> + Send + Sync + 'static,
        backstage: Backstage,
        is_check: fn(&str) -> bool,
    ) -> Self {
        Self {
            agent_browser: Arc::new(agent_browser),
            check_address: Arc::new(check_address),
            backstage,
            is_check,
        }
    }

    /// Those of one agent.
    pub fn for_agent(&self) -> Arc<dyn Hands> {
        let open = Open::default();
        Arc::new(AgentHands {
            shared: self.clone(),
            desk: Mutex::new(Desk {
                open: open.clone(),
                ..Desk::default()
            }),
            open,
        })
    }
}

struct AgentHands {
    shared: HandsInBrowser,
    desk: Mutex<Desk>,
    open: Open,
}

/// The open tabs by their numbers in the browser, and the way to close them while a step still runs in one.
type Open = Arc<Mutex<(Option<Arc<DevTools>>, Vec<String>)>>;

/// The tabs of one agent.
#[derive(Default)]
struct Desk {
    devtools: Option<Arc<DevTools>>,
    sheets: Vec<Sheet>,
    /// The number of the tab in use.
    current: u32,
    /// Numbers are never given twice.
    opened: u32,
    notes: Vec<String>,
    open: Open,
}

impl Hands for AgentHands {
    fn perform(&self, settings: &BrowserSettings, steps: &[Step]) -> Course {
        let mut desk = self.desk.lock().unwrap();
        let mut course = Course::default();
        if let Err(reason) = desk.connect(&self.shared, settings) {
            course
                .gains
                .push(Err(format!("the agent browser does not start: {reason}")));
            return course;
        }
        let _drawn = self.shared.backstage.entered();
        let acts = steps.iter().any(Step::acts);
        let before = acts.then(|| desk.seen()).flatten();
        for step in steps {
            let gain = desk.perform(step, &self.shared);
            let failed = gain.is_err();
            course.gains.push(gain);
            if failed {
                break;
            }
        }
        desk.tell_questions();
        let after = acts.then(|| desk.seen()).flatten();
        let changes = after.map(|after| after.changes(before));
        let place = desk.sheet().ok().and_then(|sheet| sheet.place().ok());
        course.place = place.map(|(address, title, _)| Place {
            address,
            title,
            changes,
        });
        course.notes = std::mem::take(&mut desk.notes);
        course
    }

    fn close(&self) {
        // Whatever still runs there fails at once.
        let (devtools, targets) = std::mem::take(&mut *self.open.lock().unwrap());
        for target in targets {
            let target = json!({ "targetId": target });
            let _ = devtools
                .as_ref()
                .map(|devtools| devtools.call(None, "Target.closeTarget", target, PATIENCE));
        }
        let mut desk = self.desk.lock().unwrap();
        desk.sheets.clear();
        // The connection ends with it.
        desk.devtools = None;
    }
}

/// What was on a page at one time.
struct Seen {
    tab: u32,
    /// When its document began.
    since: f64,
    outline: Outline,
}

impl Seen {
    fn changes(self, before: Option<Self>) -> Changes {
        match before {
            Some(before) if before.tab == self.tab && before.since == self.since => {
                self.outline.changes(&before.outline)
            }
            _ => Changes::Page(self.outline.usable()),
        }
    }
}

impl Desk {
    fn connect(
        &mut self,
        shared: &HandsInBrowser,
        settings: &BrowserSettings,
    ) -> Result<(), String> {
        if let Some(devtools) = &self.devtools
            && !devtools.is_closed()
        {
            return Ok(());
        }
        if !self.sheets.is_empty() {
            self.sheets.clear();
            self.notes
                .push("The agent browser was closed meanwhile, and your tabs with it.".into());
        }
        let address = (shared.agent_browser)(settings, None)?;
        self.devtools = Some(Arc::new(DevTools::over_socket(&address)?));
        Ok(())
    }

    /// The tab in use.
    fn sheet(&mut self) -> Result<&mut Sheet, String> {
        let current = self.current;
        let sheet = self.sheets.iter_mut().find(|sheet| sheet.number == current);
        sheet.ok_or_else(|| "no page is open; open one with `goto`".into())
    }

    fn seen(&mut self) -> Option<Seen> {
        let sheet = self.sheet().ok()?;
        let (_, _, since) = sheet.place().ok()?;
        Some(Seen {
            tab: sheet.number,
            since,
            outline: sheet.outline().ok()?,
        })
    }

    fn open(&mut self, address: &str, shared: &HandsInBrowser) -> Result<(), String> {
        let devtools = self
            .devtools
            .as_ref()
            .ok_or("the agent browser is closed")?;
        let tab = Tab::for_use(devtools, address, shared.is_check)?;
        self.add(tab);
        self.settle(shared)
    }

    fn add(&mut self, tab: Tab) {
        self.opened += 1;
        self.current = self.opened;
        {
            let mut open = self.open.lock().unwrap();
            open.0 = self.devtools.clone();
            open.1.push(tab.target.clone());
        }
        self.sheets.push(Sheet::new(tab, self.opened));
    }

    /// Lets a page load, and says if it asks for a proof of a human.
    fn settle(&mut self, shared: &HandsInBrowser) -> Result<(), String> {
        let sheet = self.sheet()?;
        sheet.tab.settle(SETTLE);
        let status = sheet.tab.response().status;
        let (address, title, _) = sheet.place()?;
        if (shared.is_check)(&title) {
            return Err(format!(
                "the website asks for a proof that a human is there. Show the user {address} with `show_page` and the reason `check`"
            ));
        }
        if status >= 400 {
            self.notes
                .push(format!("The website answers with the error {status}."));
        }
        Ok(())
    }

    fn go(&mut self, address: &str, shared: &HandsInBrowser) -> Result<(), String> {
        (shared.check_address)(address)?;
        let Ok(sheet) = self.sheet() else {
            return self.open(address, shared);
        };
        sheet.tab.go(address, LOAD)?;
        sheet.tab.settle(SETTLE);
        let (_, title, _) = sheet.place()?;
        if (shared.is_check)(&title) {
            // Such a check never lets a tab in that is looked at by a program, so a fresh one takes its place.
            let number = sheet.number;
            self.sheets.retain(|sheet| sheet.number != number);
            return self.open(address, shared);
        }
        self.settle(shared)
    }

    fn perform(&mut self, step: &Step, shared: &HandsInBrowser) -> Result<Gain, String> {
        let gain = self.step(step, shared)?;
        if matches!(
            step,
            Step::Click(..)
                | Step::Press(_)
                | Step::Select(..)
                | Step::Check(..)
                | Step::Drag(..)
                | Step::Upload(..)
                | Step::Run(_)
                | Step::Fill { submit: true, .. }
        ) {
            if let Ok(sheet) = self.sheet() {
                sheet.rest();
            }
            self.follow(shared);
        }
        Ok(gain)
    }

    fn step(&mut self, step: &Step, shared: &HandsInBrowser) -> Result<Gain, String> {
        let told = |text: Option<String>| text.map_or(Gain::Nothing, Gain::Text);
        let history = |way: i32| format!("() => {{ history.go({way}); }}");
        match step {
            Step::Go(address) => self.go(address, shared)?,
            Step::OpenTab(Some(address)) => self.open(address, shared)?,
            // Without an address there is nothing to do yet.
            Step::OpenTab(None) => self.current = 0,
            Step::Back | Step::Forward | Step::Reload => {
                let sheet = self.sheet()?;
                let (_, _, before) = sheet.place()?;
                let page = sheet.tab.page();
                match step {
                    Step::Reload => sheet.tab.press(&page, "Page.reload", json!({}))?,
                    _ => {
                        let way = history(if *step == Step::Back { -1 } else { 1 });
                        sheet.tab.script(&page, &way, &[])?;
                    }
                }
                sheet.tab.wait(Duration::from_millis(300));
                self.settle(shared)?;
                let (_, _, after) = self.sheet()?.place()?;
                if after == before && *step != Step::Reload {
                    self.notes.push("The page has stayed the same; maybe there is no way in that direction, or only its content has changed.".into());
                }
            }
            Step::Click(target, press) => self.sheet()?.click(target, *press)?,
            Step::Hover(target) => self.sheet()?.hover(target)?,
            Step::Drag(from, to) => self.sheet()?.drag(from, to)?,
            Step::Fill {
                target,
                text,
                submit,
            } => {
                let sheet = self.sheet()?;
                let other = sheet.fill(target, text)?;
                if *submit {
                    sheet.press_keys("Enter", shared.backstage.front())?;
                }
                return Ok(told(
                    other.map(|value| format!("the field now contains {value:?}")),
                ));
            }
            Step::Type(text) => self.sheet()?.type_text(text, shared.backstage.front())?,
            Step::Press(keys) => self.sheet()?.press_keys(keys, shared.backstage.front())?,
            Step::Select(target, wanted) => {
                let other = self.sheet()?.select(target, wanted)?;
                return Ok(told(other.map(|label| format!("chosen: {label:?}"))));
            }
            Step::Check(target, on) => self.sheet()?.check(target, *on)?,
            Step::Scroll(to) => return Ok(told(self.sheet()?.scroll(to)?)),
            Step::Upload(target, files) => self.sheet()?.upload(target, files)?,
            Step::Dialog(accept, entered) => {
                self.sheet()?.tab.answer = Some((*accept, entered.clone()))
            }
            Step::Wait(awaited) => {
                let sheet = self.sheet()?;
                let until = Instant::now() + AWAITED;
                match awaited {
                    Awaited::Time(time) => {
                        let time = Duration::from_millis((*time).into());
                        sheet.tab.wait(time.min(AWAITED));
                    }
                    Awaited::Text(words) => sheet.await_text(words, until)?,
                    Awaited::Element(target) => sheet.await_element(target, until)?,
                }
            }
            Step::Tabs => return Ok(Gain::Text(self.tabs())),
            Step::UseTab(number) => {
                if !self.sheets.iter().any(|sheet| sheet.number == *number) {
                    return Err(format!("you have no tab {number}:\n{}", self.tabs()));
                }
                self.current = *number;
            }
            Step::CloseTab(number) => {
                let number = number.unwrap_or(self.current);
                let before = self.sheets.len();
                self.sheets.retain(|sheet| sheet.number != number);
                if self.sheets.len() == before {
                    return Err(format!("you have no tab {number}:\n{}", self.tabs()));
                }
                if self.current == number {
                    self.current = self.sheets.last().map_or(0, |sheet| sheet.number);
                }
            }
            Step::Look { target, usable, .. } => {
                let sheet = self.sheet()?;
                let outline = match target {
                    Some(target) => sheet.outline_of(target)?,
                    None => sheet.outline()?,
                };
                return Ok(Gain::Outline(if *usable {
                    outline.usable()
                } else {
                    outline
                }));
            }
            Step::Find(words) => {
                let found = self.sheet()?.outline()?.with(words);
                if found.items.is_empty() {
                    return Ok(Gain::Text(format!("{words:?} is not on the page")));
                }
                return Ok(Gain::Outline(found));
            }
            Step::Get(detail, target) => {
                return Ok(Gain::Text(self.sheet()?.detail(*detail, target.as_ref())?));
            }
            Step::Picture(target) => {
                let picture =
                    self.sheet()?
                        .picture(target.as_ref(), PICTURE, shared.backstage.front())?;
                let picture = BASE64_STANDARD
                    .decode(picture)
                    .map_err(|err| err.to_string())?;
                return Ok(Gain::Picture(picture));
            }
            Step::Run(code) => return Ok(Gain::Text(self.sheet()?.run(code)?)),
        }
        Ok(Gain::Nothing)
    }

    fn tabs(&mut self) -> String {
        let current = self.current;
        let lines: Vec<_> = self
            .sheets
            .iter_mut()
            .map(|sheet| {
                let (address, title, _) = sheet.place().unwrap_or_default();
                let sign = if sheet.number == current { "* " } else { "  " };
                format!("{sign}{} \"{title}\" — {address}", sheet.number)
            })
            .collect();
        match lines.is_empty() {
            true => "No tab is open.".into(),
            false => lines.join("\n"),
        }
    }

    /// Takes over the tabs that the pages have opened, and lets go of those they have closed.
    fn follow(&mut self, shared: &HandsInBrowser) {
        let Some(devtools) = self.devtools.clone() else {
            return;
        };
        let Ok(all) = devtools.call(None, "Target.getTargets", json!({}), PATIENCE) else {
            return;
        };
        let all: Vec<_> = all["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .collect();
        let is_own = |sheets: &[Sheet], id: &str| sheets.iter().any(|sheet| sheet.tab.target == id);
        let new: Vec<_> = all
            .iter()
            .filter(|target| {
                target["type"] == "page" && is_own(&self.sheets, &text(&target["openerId"]))
            })
            .map(|target| text(&target["targetId"]))
            .filter(|id| !is_own(&self.sheets, id))
            .collect();
        for target in new {
            match Tab::taken_over(&devtools, target, shared.is_check) {
                Ok(tab) => {
                    self.add(tab);
                    self.notes.push(format!(
                        "The page has opened tab {}, which is now in use.",
                        self.current
                    ));
                    if let Err(reason) = self.settle(shared) {
                        self.notes.push(format!("In it, {reason}."));
                    }
                }
                Err(reason) => self.notes.push(format!(
                    "The page has opened a tab that cannot be used: {reason}."
                )),
            }
        }
        let before = self.sheets.len();
        self.sheets.retain(|sheet| {
            all.iter()
                .any(|target| target["targetId"] == *sheet.tab.target)
        });
        if self.sheets.len() < before && self.sheet().is_err() {
            self.current = self.sheets.last().map_or(0, |sheet| sheet.number);
            self.notes.push(match self.current {
                0 => "The page has closed its tab.".into(),
                current => format!("The page has closed its tab, and tab {current} is now in use."),
            });
        }
    }

    fn tell_questions(&mut self) {
        for sheet in &mut self.sheets {
            sheet.tab.take_events();
            for (message, accepted) in std::mem::take(&mut sheet.tab.said) {
                self.notes.push(match accepted {
                    true => format!("The page has said {message:?}, which was accepted."),
                    false => format!("The page has asked {message:?}, which was declined. To accept it, put `dialog accept` before the step."),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Child, Command, Stdio};

    use riggy_domain::clicking::{By, Detail, Name, Press, Target};

    use super::super::browser::program;
    use super::super::website::website;
    use super::*;

    const FORM: &str = include_str!("scripts/using/trial.html");
    const INNER: &str = "<button onclick=\"textContent = 'Inner pressed'\">Inner</button>";

    /// A browser like the one of the agents. It ends with this value.
    struct Trial(Child, std::path::PathBuf);

    impl Trial {
        fn started() -> Option<(Self, String)> {
            let folder = std::env::temp_dir().join(format!("riggy-hands-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let child = Command::new(program()?)
                .args(["--remote-debugging-port=0", "--headless", "--no-first-run"])
                .arg(format!("--user-data-dir={}", folder.display()))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let trial = Self(child, folder);
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                let port = std::fs::read_to_string(trial.1.join("DevToolsActivePort"));
                if let Some((port, path)) =
                    port.as_ref().ok().and_then(|port| port.split_once('\n'))
                {
                    return Some((trial, format!("ws://127.0.0.1:{port}{path}")));
                }
                assert!(Instant::now() < until, "the browser does not start");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    fn name(text: &str) -> Name {
        Name {
            text: text.into(),
            is_exact: false,
        }
    }

    fn label(text: &str) -> Target {
        Target::only(By::Label(name(text)))
    }

    fn click(text: &str) -> Step {
        Step::Click(Target::only(By::Text(name(text))), Press::Once)
    }

    fn fill(field: &str, text: &str) -> Step {
        Step::Fill {
            target: label(field),
            text: text.into(),
            submit: false,
        }
    }

    /// What is new on the page after these steps, which all have to work.
    fn new(hands: &dyn Hands, steps: &[Step]) -> Vec<String> {
        let course = hands.perform(&BrowserSettings::default(), steps);
        assert!(course.gains.iter().all(Result::is_ok), "{course:?}");
        match course.place.unwrap().changes {
            Some(Changes::Parts { new, .. }) => new,
            other => panic!("{other:?}"),
        }
    }

    /// One test for everything, so that only one browser has to start. Computers without one have nothing to test.
    #[test]
    fn an_agent_uses_a_page_in_all_ways() {
        let Some((trial, address)) = Trial::started() else {
            return;
        };
        let website = website(&[("/", "text/html", FORM), ("/inner", "text/html", INNER)]);
        let shared = HandsInBrowser::new(
            Box::new(move |_, _| Ok(address.clone())),
            |_| Ok(()),
            Backstage::new(&trial.1, "none"),
            |_| false,
        );
        let hands = shared.for_agent();
        let hands = hands.as_ref();
        let fault = |steps: &[Step]| {
            let course = hands.perform(&BrowserSettings::default(), steps);
            course.gains.last().unwrap().clone().unwrap_err()
        };
        assert!(fault(&[click("Send")]).contains("no page is open"));
        let course = hands.perform(&BrowserSettings::default(), &[Step::Go(website.clone())]);
        let Some(Changes::Page(list)) = course.place.unwrap().changes else {
            panic!("a new page is listed");
        };
        let list = list.told(99).0;
        for line in [
            "textbox \"Name\"",
            "  e4 radio \"Small\"",
            "(Germany | France)",
            "button \"Inner\"",
            "button \"Shadow\"",
            "clickable \"Press me\"",
        ] {
            assert!(list.contains(line), "{line} in {list}");
        }

        let steps = [
            fill("Name", "Ada"),
            fill("Day", "2027-02-03"),
            fill("Amount", "7"),
            Step::Check(label("Small"), true),
            Step::Check(label("Agree"), true),
            Step::Select(label("Country"), "france".into()),
            click("Send"),
        ];
        let sent = new(hands, &steps).join("\n");
        assert!(sent.contains("Ada,2027-02-03,7,s,on,France"), "{sent}");

        assert!(
            new(hands, &[click("Press me")])
                .join("")
                .contains("Div pressed")
        );
        assert!(
            new(hands, &[click("Shadow")])
                .join("")
                .contains("Shadow pressed")
        );
        assert!(
            new(hands, &[click("Inner")])
                .join("")
                .contains("Inner pressed")
        );
        assert!(new(hands, &[click("Ask")]).join("").contains("No"));
        let accepted = [Step::Dialog(true, None), click("Ask")];
        assert!(new(hands, &accepted).join("").contains("Yes"));
        let typed = [
            fill("Name", ""),
            Step::Type("Bo".into()),
            Step::Press("Backspace Enter".into()),
        ];
        assert!(new(hands, &typed).join("").contains("status \"B,"));
        let dragged = [Step::Drag(
            Target::only(By::Css("#from".into())),
            Target::only(By::Css("#to".into())),
        )];
        assert!(new(hands, &dragged).join("").contains("Dropped"));

        assert!(fault(&[click("Off")]).contains("switched off"));
        assert!(
            fault(&[click("Cover"), click("Press me")]).contains("lies over it: div \"Accept\"")
        );
        new(hands, &[click("Accept")]);

        let steps = [
            Step::Picture(None),
            Step::Click(Target::only(By::Spot(5, 5)), Press::Once),
        ];
        let course = hands.perform(&BrowserSettings::default(), &steps);
        assert!(
            matches!(&course.gains[0], Ok(Gain::Picture(picture)) if picture.starts_with(b"\xff\xd8"))
        );
        assert_eq!(course.gains[1], Ok(Gain::Nothing));

        let course = hands.perform(
            &BrowserSettings::default(),
            &[click("New tab"), Step::Get(Detail::Address, None)],
        );
        assert_eq!(course.gains[1], Ok(Gain::Text(format!("{website}/inner"))));
        assert!(course.notes[0].contains("opened tab 2"));
        hands.close();
        assert!(fault(&[click("Inner")]).contains("no page is open"));
    }
}
