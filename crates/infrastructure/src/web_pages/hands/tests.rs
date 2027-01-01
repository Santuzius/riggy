use std::process::{Child, Command, Stdio};

use riggy_domain::clicking::{By, Detail, Name, Press, Target};

use super::super::browser::program;
use super::super::website::website;
use super::*;

const FORM: &str = include_str!("../scripts/using/trial.html");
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
            if let Some((port, path)) = port.as_ref().ok().and_then(|port| port.split_once('\n')) {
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
    assert!(fault(&[click("Cover"), click("Press me")]).contains("lies over it: div \"Accept\""));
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
