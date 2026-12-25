//! The settings for the user: a menu of pages, shown on a monitor of the room or in a window of its own. The panel holds no rules: it shows what the core reports and asks for changes. Its frame and its style are in `godot/settings/`.

mod desk;
mod pages;
mod preview;
mod rows;
mod window;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use godot::classes::{
    Button, ButtonGroup, IPanelContainer, Label, MarginContainer, PanelContainer, ScrollContainer,
    VBoxContainer,
};
use godot::global::HorizontalAlignment;
use godot::prelude::*;
use riggy_domain::messages::{Event, Request};

use self::pages::{LOOK, PAGES};
use self::preview::Preview;
use self::rows::{Page, SharedDesk};

/// How long a complaint can be read.
const COMPLAINT: Duration = Duration::from_secs(12);

#[derive(GodotClass)]
#[class(base = PanelContainer, init)]
pub struct SettingsPanel {
    base: Base<PanelContainer>,
    /// Where the buttons of the menu, Riggy and the pages belong.
    #[export]
    menu: OnEditor<Gd<VBoxContainer>>,
    #[export]
    stand: OnEditor<Gd<MarginContainer>>,
    #[export]
    scroll: OnEditor<Gd<ScrollContainer>>,
    #[export]
    column: OnEditor<Gd<MarginContainer>>,
    /// What has gone wrong.
    #[export]
    trouble: OnEditor<Gd<Label>>,
    /// Shows Riggy as it is dressed.
    #[export]
    preview: OnEditor<Gd<PackedScene>>,
    desk: SharedDesk,
    pages: Vec<Page>,
    /// The page the user has chosen, and the one that is open.
    chosen: Rc<Cell<usize>>,
    open: Option<usize>,
    riggy: Option<Gd<Preview>>,
    complained: Option<Instant>,
}

#[godot_api]
impl IPanelContainer for SettingsPanel {
    fn ready(&mut self) {
        let mut group = ButtonGroup::new_gd();
        group.set_allow_unpress(false);
        for (number, (name, page)) in PAGES.iter().enumerate() {
            let mut page = page(self.desk.clone());
            page.node().clone().hide();
            self.column.add_child(page.node());
            page.refresh(&self.desk.borrow());
            self.pages.push(page);

            let mut button = Button::new_alloc();
            button.set_text(*name);
            button.set_theme_type_variation("PageButton");
            button.set_text_alignment(HorizontalAlignment::LEFT);
            button.set_toggle_mode(true);
            button.set_button_group(&group);
            button.set_pressed_no_signal(number == 0);
            let chosen = self.chosen.clone();
            button
                .signals()
                .pressed()
                .connect(move || chosen.set(number));
            self.menu.add_child(&button);
        }
    }

    fn process(&mut self, _delta: f64) {
        let chosen = self.chosen.get();
        let turned = self.open.replace(chosen) != Some(chosen);
        if turned {
            self.turn_to(chosen);
        }
        let stale = self.desk.borrow_mut().is_stale();
        if stale {
            for page in &mut self.pages {
                page.refresh(&self.desk.borrow());
            }
        }
        if (stale || turned)
            && let Some(riggy) = &mut self.riggy
        {
            let desk = self.desk.borrow();
            riggy.bind_mut().dress(&desk.settings().view.look);
        }
        self.show_trouble();
    }
}

impl SettingsPanel {
    pub fn hear(&mut self, event: &Event) {
        self.desk.borrow_mut().hear(event);
    }

    /// What the user has changed or wants, for the core.
    pub fn requests(&mut self) -> Vec<Request> {
        self.desk.borrow_mut().requests()
    }

    fn turn_to(&mut self, chosen: usize) {
        for (number, page) in self.pages.iter().enumerate() {
            page.node().clone().set_visible(number == chosen);
        }
        self.scroll.set_v_scroll(0);
        let shows_riggy = PAGES[chosen].0 == LOOK;
        self.stand.set_visible(shows_riggy);
        // Riggy is there only while someone sees it, since it needs memory and moves.
        if let Some(mut riggy) = self.riggy.take() {
            riggy.queue_free();
        }
        if shows_riggy {
            let riggy = self.preview.instantiate_as::<Preview>();
            self.stand.add_child(&riggy);
            self.riggy = Some(riggy);
        }
    }

    fn show_trouble(&mut self) {
        if let Some(trouble) = self.desk.borrow_mut().trouble() {
            self.trouble.set_text(&trouble);
            self.trouble.show();
            self.complained = Some(Instant::now());
        } else if self
            .complained
            .is_some_and(|time| time.elapsed() > COMPLAINT)
        {
            self.trouble.hide();
            self.complained = None;
        }
    }
}
