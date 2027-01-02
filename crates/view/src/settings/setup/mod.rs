//! The guided setup: a few steps with the most important settings, in place of the menu with the pages. Each step is a page made of the same parts.

mod scene;
mod steps;

use std::time::{Duration, Instant};

use godot::classes::{
    Button, IMarginContainer, Label, MarginContainer, ProgressBar, ScrollContainer,
};
use godot::prelude::*;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::greeting::{Greeting, Scene};
use riggy_domain::screens::{Area, Screen};

use self::scene::{Arrangement, arrangement, requests};
use self::steps::{Kind, Step, steps};
use super::rows::SharedDesk;

/// The Riggies follow the window once it has kept its place for this long.
const SETTLED: Duration = Duration::from_millis(400);

#[derive(GodotClass)]
#[class(base = MarginContainer, init)]
pub struct SetupPanel {
    base: Base<MarginContainer>,
    /// How far the user has come, in words and as a bar.
    #[export]
    count: OnEditor<Gd<Label>>,
    #[export]
    progress: OnEditor<Gd<ProgressBar>>,
    /// What the present step is about.
    #[export]
    title: OnEditor<Gd<Label>>,
    #[export]
    text: OnEditor<Gd<Label>>,
    #[export]
    scroll: OnEditor<Gd<ScrollContainer>>,
    #[export]
    column: OnEditor<Gd<MarginContainer>>,
    /// Leads back to the settings, only for who has been through the setup before: without it a new Riggy does nothing.
    #[export]
    leave: OnEditor<Gd<Button>>,
    #[export]
    back: OnEditor<Gd<Button>>,
    #[export]
    next: OnEditor<Gd<Button>>,
    desk: SharedDesk,
    steps: Vec<Step>,
    /// The number of the step that is open; none while the setup is closed.
    open: Option<usize>,
    window: Area,
    screens: Vec<Screen>,
    /// When the window was moved or resized last.
    moved: Option<Instant>,
    arrangement: Arrangement,
    /// What the Riggies were asked to do last.
    greeting: Option<(Scene, Greeting)>,
}

#[godot_api]
impl IMarginContainer for SetupPanel {
    fn ready(&mut self) {
        let this = self.to_gd();
        let mut leave = self.leave.signals();
        leave
            .pressed()
            .connect_other(&this, |this: &mut Self| this.desk.borrow_mut().end_setup());
        let mut back = self.back.signals();
        back.pressed()
            .connect_other(&this, |this: &mut Self| this.go(-1));
        let mut next = self.next.signals();
        next.pressed()
            .connect_other(&this, |this: &mut Self| this.go(1));
    }
}

impl SetupPanel {
    /// Makes the steps, which change these settings.
    pub fn begin(&mut self, desk: &SharedDesk) {
        self.desk = desk.clone();
        self.steps = steps(desk).into();
        for step in &mut self.steps {
            step.page.node().clone().hide();
            self.column.add_child(step.page.node());
            step.page.refresh(&desk.borrow());
        }
    }

    pub fn stand_in(&mut self, window: Area, screens: &[Screen]) {
        if self.window != window || self.screens != screens {
            self.window = window;
            self.screens = screens.to_vec();
            self.moved = Some(Instant::now());
        }
    }

    /// Opens and closes the setup as the user wants, and shows what has changed.
    pub fn keep_fresh(&mut self, stale: bool) {
        let is_wanted = self.desk.borrow().is_setting_up();
        if is_wanted != self.open.is_some() {
            self.turn_to(is_wanted.then_some(0));
        }
        // With the settings of a file, only the agents still have to get to know Riggy.
        if self.desk.borrow_mut().was_imported() && is_wanted {
            self.turn_to(self.place_of(Kind::Agents));
        }
        if stale {
            for step in &mut self.steps {
                step.page.refresh(&self.desk.borrow());
            }
            self.show_progress();
        }
        self.greet();
    }

    /// The numbers of the steps that the choices of the user leave.
    fn wanted(&self) -> Vec<usize> {
        let desk = self.desk.borrow();
        let steps = self.steps.iter().enumerate();
        steps
            .filter(|(_, step)| (step.is_wanted)(desk.settings()))
            .map(|(number, _)| number)
            .collect()
    }

    /// The number of this step, or of the one after it if that is left out.
    fn place_of(&self, kind: Kind) -> Option<usize> {
        let place = self.steps.iter().position(|step| step.kind == kind)?;
        self.wanted().into_iter().find(|&number| number >= place)
    }

    /// Goes to the step that is this many further; after the last one the setup ends.
    fn go(&mut self, by: isize) {
        let wanted = self.wanted();
        let Some(open) = self.open else { return };
        let place = wanted.iter().position(|&number| number == open);
        let place = place.unwrap_or_default().checked_add_signed(by);
        match place.and_then(|place| wanted.get(place)) {
            Some(&step) => self.turn_to(Some(step)),
            None if by > 0 => self.desk.borrow_mut().end_setup(),
            None => {}
        }
    }

    fn turn_to(&mut self, open: Option<usize>) {
        self.open = open;
        for (number, step) in self.steps.iter().enumerate() {
            step.page.node().clone().set_visible(Some(number) == open);
        }
        self.scroll.set_v_scroll(0);
        self.show_progress();
    }

    fn show_progress(&mut self) {
        let Some(open) = self.open else { return };
        let wanted = self.wanted();
        let place = wanted.iter().position(|&number| number == open);
        let place = place.unwrap_or_default() + 1;
        // One that may still be left out counts until then, so that the number does not grow.
        let steps = self.steps.iter().enumerate();
        let ahead = steps.filter(|(number, _)| *number > open || wanted.contains(number));
        let whole = ahead.count();
        self.count.set_text(&format!("Step {place} of {whole}"));
        self.progress.set_value(place as f64 / whole as f64);
        let step = &self.steps[open];
        self.title.set_text(step.title);
        self.text.set_text(step.text);
        self.back.set_visible(place > 1);
        let is_last = place == wanted.len();
        let was_set_up = self.desk.borrow().settings().set_up;
        self.leave.set_visible(was_set_up && !is_last);
        self.next.set_text(if is_last { "Finish" } else { "Next" });
    }

    /// Lets the Riggies come, answer and leave, and makes space for them.
    fn greet(&mut self) {
        let is_asked = self
            .open
            .is_some_and(|open| self.steps[open].kind == Kind::Mascots);
        let greeting = match self.desk.borrow().wants_mascots() {
            _ if !is_asked => None,
            None => Some(Greeting::Hello),
            Some(true) => Some(Greeting::Welcome),
            Some(false) => None,
        };
        let has_settled = self.moved.is_none_or(|time| time.elapsed() > SETTLED);
        if greeting.is_some() && !has_settled {
            return;
        }
        let arranged = greeting.and_then(|_| {
            let used = self.desk.borrow().settings().agents.used.clone();
            let mut riggies: Vec<_> = used.into_iter().collect();
            if riggies.is_empty() {
                riggies.push(AgentProgram::HOST);
            }
            arrangement(&riggies, self.window, &self.screens)
        });
        let arranged = arranged.unwrap_or_default();
        if arranged.margins != self.arrangement.margins {
            let (left, right) = arranged.margins;
            let mut base = self.base_mut();
            base.add_theme_constant_override("margin_left", left);
            base.add_theme_constant_override("margin_right", right);
        }
        let wanted = greeting
            .filter(|_| !arranged.scene.is_empty())
            .map(|greeting| (arranged.scene.clone(), greeting));
        self.arrangement = arranged;
        for request in requests(self.greeting.as_ref(), wanted.as_ref()) {
            self.desk.borrow_mut().ask(request);
        }
        self.greeting = wanted;
    }
}
