use super::*;

fn title(number: u32) -> Title {
    Title {
        number,
        name: "Name".into(),
    }
}

const LONG: Duration = Duration::from_secs(10);
const SHORT: Duration = Duration::from_millis(20);

fn agent(id: u64, name: &str) -> Caller {
    Caller {
        id: AgentId(id),
        name: name.into(),
        ancestors: Vec::new(),
    }
}

fn asks(employees: &Employees, caller: &Caller, report: Option<&str>, patience: Duration) -> Next {
    employees.next(caller, About::default(), report.map(Into::into), patience)
}

#[test]
fn an_employee_gets_a_task_and_reports() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    assert!(matches!(
        asks(&employees, &codex, None, SHORT),
        Next::Nothing(_)
    ));
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| asks(&employees, &codex, None, LONG));
        assert_eq!(
            employees.send(&main, "codex", "Name".into(), "Count".into()),
            Ok(1)
        );
        let Next::Task(task) = waiting.join().unwrap() else {
            panic!("no task");
        };
        assert_eq!(
            (task.text.as_str(), task.sender.as_str()),
            ("Count", "Claude Code")
        );
        // It may have missed it, as when the user interrupts it.
        assert_eq!(asks(&employees, &codex, None, LONG), Next::Again(task));
        assert_eq!(employees.progress(codex.id, "Half".into(), false), Ok(0));
        assert_eq!(
            employees.reports(main.id, LONG)[0].kind,
            ReportKind::Progress
        );
        let done = scope.spawn(|| employees.reports(main.id, LONG));
        asks(&employees, &codex, Some("Seven"), SHORT);
        let done = done.join().unwrap();
        assert_eq!(
            (done[0].kind, done[0].text.as_str()),
            (ReportKind::Done, "Seven")
        );
    });
    // Nothing is open any more, so nobody waits.
    assert!(employees.reports(main.id, LONG).is_empty());
    assert!(employees.progress(codex.id, "More".into(), false).is_err());
}

/// What the employer learns that waits this long, whether it takes it or not.
fn news(employees: &Employees, employer: &str, patience: Duration, is_taken: bool) -> News {
    let mut news = None;
    employees.wait_for(employer, patience, |found| {
        news = Some(found.clone());
        is_taken
    });
    news.unwrap()
}

#[test]
fn an_employer_waits_for_the_end_of_a_task_and_gets_everything_then() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    let waits = |patience, is_taken| news(&employees, "Claude Code", patience, is_taken);
    assert_eq!(waits(LONG, true), News::Nothing);
    asks(&employees, &codex, None, Duration::ZERO);
    employees
        .send(&main, "Codex", "Name".into(), "Count".into())
        .unwrap();
    // Nobody has begun it.
    assert_eq!(waits(SHORT, true), News::Silent("Codex".into()));
    asks(&employees, &codex, None, Duration::ZERO);
    assert_eq!(news(&employees, "OpenCode", LONG, true), News::Nothing);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| waits(LONG, false));
        employees.progress(codex.id, "Half".into(), false).unwrap();
        std::thread::sleep(SHORT);
        assert!(!waiting.is_finished());
        asks(&employees, &codex, Some("Seven"), Duration::ZERO);
        let News::Reports(reports) = waiting.join().unwrap() else {
            panic!("no reports");
        };
        let texts: Vec<_> = reports.iter().map(|report| report.text.as_str()).collect();
        assert_eq!(texts, ["Half", "Seven"]);
    });
    // The first one did not get it.
    assert!(matches!(waits(LONG, true), News::Reports(reports) if reports.len() == 2));
    assert_eq!(waits(LONG, true), News::Nothing);
}

#[test]
fn an_employer_need_not_wait_for_who_has_left() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    let begin = || {
        asks(&employees, &codex, None, Duration::ZERO);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
    };
    for (who, is_told) in [(codex.id, true), (main.id, false)] {
        begin();
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| news(&employees, "Claude Code", LONG, true));
            std::thread::sleep(SHORT);
            assert!(!waiting.is_finished());
            employees.left(who);
            let news = waiting.join().unwrap();
            assert_eq!(matches!(news, News::Reports(_)), is_told, "{news:?}");
        });
    }
}

#[test]
fn who_is_held_waits_for_a_task_until_the_user_stops_it() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    let begin = |report: Option<&str>| {
        let about = About {
            thread: Some("a".into()),
            ..About::default()
        };
        employees.next(&codex, about, report.map(Into::into), Duration::ZERO)
    };
    assert_eq!(employees.hold("a", || true), Released::Free);
    begin(None);
    assert_eq!(employees.hold("b", || true), Released::Free);
    std::thread::scope(|scope| {
        let held = scope.spawn(|| employees.hold("a", || true));
        std::thread::sleep(SHORT);
        assert!(!held.is_finished() && employees.outlines()[0].waits);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        assert_eq!(held.join().unwrap(), Released::Task("Claude Code".into()));
    });
    assert!(matches!(begin(None), Next::Task(_)));
    // It asks the user something in the middle of the task.
    assert_eq!(employees.hold("a", || true), Released::Free);
    begin(Some("Seven"));
    let stopped = employees.hold("a", || false);
    assert_eq!(stopped, Released::Stopped(codex.clone()));
    assert!(employees.outlines()[0].rests);
    // The user talks with it about something else.
    assert_eq!(employees.hold("a", || true), Released::Free);
    begin(None);
    assert!(!employees.outlines()[0].rests);
}

#[test]
fn who_waits_for_the_user_is_not_silent() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    asks(&employees, &codex, None, Duration::ZERO);
    employees
        .send(&main, "Codex", "Name".into(), "Count".into())
        .unwrap();
    asks(&employees, &codex, None, SHORT);
    let half = employees.progress(codex.id, "Half".into(), true);
    assert_eq!(half, Ok(0));
    assert!(employees.outlines()[0].waits_for_user);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| news(&employees, "Claude Code", SHORT, true));
        std::thread::sleep(5 * SHORT);
        assert!(!waiting.is_finished());
        // Its next call shows that the user has answered.
        assert!(matches!(
            asks(&employees, &codex, None, SHORT),
            Next::Again(_)
        ));
        assert_eq!(waiting.join().unwrap(), News::Silent("Codex".into()));
    });
    assert!(!employees.outlines()[0].waits_for_user);
}

#[test]
fn names_are_unique_and_employees_send_nothing() {
    let employees = Employees::default();
    let main = agent(1, "Claude Code");
    assert!(
        employees
            .send(&main, "Codex", "Name".into(), String::new())
            .is_err()
    );
    for id in [2, 3] {
        asks(&employees, &agent(id, "Codex"), None, Duration::ZERO);
    }
    let names: Vec<_> = employees.outlines().into_iter().map(|h| h.name).collect();
    assert_eq!(names, ["Codex", "Codex 2"]);
    assert!(
        employees
            .send(&agent(2, "Codex"), "Codex 2", "Name".into(), String::new())
            .is_err()
    );
    let refused = employees
        .send(&main, "Pi", "Name".into(), String::new())
        .unwrap_err();
    assert!(refused.ends_with("Codex, Codex 2"));
}

#[test]
fn who_leaves_keeps_nobody_waiting() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    asks(&employees, &codex, None, Duration::ZERO);
    employees
        .send(&main, "Codex", "Name".into(), "Count".into())
        .unwrap();
    employees.left(codex.id);
    assert_eq!(employees.reports(main.id, LONG)[0].kind, ReportKind::Left);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| asks(&employees, &codex, None, LONG));
        while !employees.outlines().iter().any(|employee| employee.waits) {
            std::thread::yield_now();
        }
        employees.left(codex.id);
        assert_eq!(waiting.join().unwrap(), Next::Over);
    });
    // A task of somebody who is gone is not begun.
    asks(&employees, &codex, None, Duration::ZERO);
    employees
        .send(&main, "Codex", "Name".into(), "Count".into())
        .unwrap();
    employees.left(main.id);
    assert!(matches!(
        asks(&employees, &codex, None, SHORT),
        Next::Nothing(_)
    ));
}

#[test]
fn waiting_ends_when_the_patience_is_over() {
    let employees = Employees::default();
    let codex = agent(2, "Codex");
    let before = Instant::now();
    let Next::Nothing(idle) = asks(&employees, &codex, None, SHORT) else {
        panic!("got a task");
    };
    assert!(before.elapsed() >= SHORT);
    assert!(idle >= SHORT);
}

#[test]
fn an_employee_can_wait_without_asking() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    let waits = |patience, is_there: bool| {
        employees.wait_for_tasks("codex", |_| patience, move || is_there)
    };
    assert!(!waits(LONG, true));
    asks(&employees, &codex, None, Duration::ZERO);
    // Nobody listens any more, or it has waited long enough.
    assert!(waits(LONG, false) && waits(SHORT, true));
    std::thread::scope(|scope| {
        let begin = || {
            let waiting = scope.spawn(|| waits(LONG, true));
            while !employees.outlines()[0].waits {
                std::thread::yield_now();
            }
            waiting
        };
        let waiting = begin();
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        assert!(waiting.join().unwrap());
        assert!(!employees.outlines()[0].waits);
        // It only learns that there is a task, so none gets lost.
        assert!(waits(LONG, true));
        assert!(matches!(
            asks(&employees, &codex, None, SHORT),
            Next::Task(_)
        ));
        asks(&employees, &codex, Some("Seven"), Duration::ZERO);
        let waiting = begin();
        employees.left(codex.id);
        assert!(!waiting.join().unwrap());
    });
}

#[test]
fn who_has_stopped_waiting_begins_anew() {
    let employees = Employees::default();
    let codex = agent(2, "Codex");
    asks(&employees, &codex, None, SHORT);
    employees.rest(codex.id);
    std::thread::sleep(SHORT);
    let Next::Nothing(idle) = asks(&employees, &codex, None, Duration::ZERO) else {
        panic!("got a task");
    };
    assert!(idle < SHORT);
}

#[test]
fn a_second_task_waits_until_the_first_is_reported() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    asks(&employees, &codex, None, Duration::ZERO);
    assert_eq!(
        employees.send(&main, "Codex", "Name".into(), "Count".into()),
        Ok(1)
    );
    assert_eq!(
        employees.send(&main, "Codex", "Name".into(), "Sort".into()),
        Ok(2)
    );
    let Next::Task(first) = asks(&employees, &codex, None, SHORT) else {
        panic!("no first task");
    };
    assert_eq!(first.text, "Count");
    assert_eq!(asks(&employees, &codex, None, SHORT), Next::Again(first));
    let Next::Task(second) = asks(&employees, &codex, Some("Done"), SHORT) else {
        panic!("no second task");
    };
    assert_eq!((second.title.number, second.text.as_str()), (2, "Sort"));
}

#[test]
fn progress_says_how_many_tasks_wait_behind_the_present_one() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    asks(&employees, &codex, None, Duration::ZERO);
    for text in ["Count", "Sort", "Check"] {
        employees
            .send(&main, "Codex", "Name".into(), text.into())
            .unwrap();
    }
    assert!(matches!(
        asks(&employees, &codex, None, SHORT),
        Next::Task(_)
    ));
    assert_eq!(employees.progress(codex.id, "Half".into(), false), Ok(2));
    assert_eq!(
        employees.reports(main.id, Duration::ZERO),
        [Report {
            task: title(1),
            employee: "Codex".into(),
            kind: ReportKind::Progress,
            text: "Half".into(),
        }]
    );
}

#[test]
fn tasks_open_or_waiting_come_back_as_left_when_an_employee_leaves() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    asks(&employees, &codex, None, Duration::ZERO);
    employees
        .send(&main, "Codex", "Name".into(), "Count".into())
        .unwrap();
    employees
        .send(&main, "Codex", "Name".into(), "Sort".into())
        .unwrap();
    assert!(matches!(
        asks(&employees, &codex, None, SHORT),
        Next::Task(_)
    ));
    employees.left(codex.id);
    assert_eq!(
        employees.reports(main.id, Duration::ZERO),
        [
            Report {
                task: title(1),
                employee: "Codex".into(),
                kind: ReportKind::Left,
                text: String::new(),
            },
            Report {
                task: title(2),
                employee: "Codex".into(),
                kind: ReportKind::Left,
                text: String::new(),
            },
        ]
    );
}

#[test]
fn an_employer_that_leaves_drops_its_reports_and_unbegun_tasks_but_keeps_open_ones() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    asks(&employees, &codex, None, Duration::ZERO);
    employees
        .send(&main, "Codex", "Name".into(), "Count".into())
        .unwrap();
    assert!(matches!(
        asks(&employees, &codex, None, SHORT),
        Next::Task(_)
    ));
    employees.progress(codex.id, "Half".into(), false).unwrap();
    employees
        .send(&main, "Codex", "Name".into(), "Sort".into())
        .unwrap();
    employees.left(main.id);
    assert!(employees.reports(main.id, Duration::ZERO).is_empty());
    let outline = employees.outlines().remove(0);
    assert_eq!((outline.task, outline.queued), (Some(title(1)), 0));
    assert_eq!(
        employees.task(codex.id).map(|task| task.text),
        Some("Count".into())
    );
    asks(&employees, &codex, Some("Seven"), Duration::ZERO);
    assert!(employees.reports(main.id, Duration::ZERO).is_empty());
}

#[test]
fn outlines_show_an_employee_its_task_and_what_waits() {
    let employees = Employees::default();
    let (main, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    let about = About {
        model: "Flash".into(),
        folder: "/work".into(),
        ..About::default()
    };
    std::thread::scope(|scope| {
        let waiting_about = about.clone();
        let waiting = scope.spawn(|| employees.next(&codex, waiting_about, None, LONG));
        while !employees.outlines().iter().any(|outline| outline.waits) {
            std::thread::yield_now();
        }
        let outline = employees.outlines().remove(0);
        assert_eq!((outline.name.as_str(), outline.about), ("Codex", about));
        assert_eq!(
            (outline.task, outline.queued, outline.waits),
            (None, 0, true)
        );
        assert!(outline.silence < LONG);
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        let Next::Task(task) = waiting.join().unwrap() else {
            panic!("no task");
        };
        assert_eq!(task.title.number, 1);
        let outline = employees.outlines().remove(0);
        assert_eq!(
            (outline.task, outline.queued, outline.waits),
            (Some(title(1)), 0, false)
        );
        employees
            .send(&main, "Codex", "Name".into(), "Sort".into())
            .unwrap();
        let outline = employees.outlines().remove(0);
        assert_eq!(
            (outline.task, outline.queued, outline.waits),
            (Some(title(1)), 1, false)
        );
    });
}
