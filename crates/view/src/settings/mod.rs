//! The settings for the user: a menu of pages, shown on a monitor of the room or in a window of its own. The panel holds no rules: it shows what the core reports and asks for changes. Its frame is in `godot/settings/`, its style in `godot/themes/`.

mod desk;
mod entries;
mod pages;
mod preview;
mod rows;
mod window;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use godot::classes::{
    Button, ButtonGroup, IPanelContainer, Label, MarginContainer, PanelContainer, ScrollContainer,
    StyleBoxFlat, VBoxContainer,
};
use godot::global::HorizontalAlignment;
use godot::prelude::*;
use riggy_domain::light::SideLight;
use riggy_domain::messages::{Event, Request};
use riggy_domain::screens::Scheme;
use riggy_domain::settings::Colours;

use self::pages::{AVATAR, EVERYDAY, PAGES, SETUP};
use self::preview::Preview;
use self::rows::{Page, SharedDesk};
use crate::avatar::light_of;
use crate::themes::theme;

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
    buttons: Vec<Gd<Button>>,
    /// The page the user has chosen, and the one that is open.
    chosen: Rc<Cell<usize>>,
    open: Option<usize>,
    /// The user is in the setup, or has just finished it.
    is_setup: bool,
    is_finished: bool,
    riggy: Option<Gd<Preview>>,
    complained: Option<Instant>,
    /// None while it has the colours of the scene.
    scheme: Option<Scheme>,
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
            let chosen = self.chosen.clone();
            button
                .signals()
                .pressed()
                .connect(move || chosen.set(number));
            self.menu.add_child(&button);
            self.buttons.push(button);
        }
    }

    fn process(&mut self, delta: f64) {
        let stale = self.desk.borrow_mut().is_stale();
        self.follow_setup();
        if self.open.is_none() && !self.desk.borrow().is_informed() {
            return;
        }
        let chosen = self.chosen.get();
        let turned = self.open.replace(chosen) != Some(chosen);
        if turned {
            self.turn_to(chosen);
        }
        if stale || turned {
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
        self.light_riggy(delta as f32);
        self.show_trouble();
    }
}

impl SettingsPanel {
    pub fn hear(&mut self, event: &Event) {
        self.desk.borrow_mut().hear(event);
    }

    /// The colours the user has chosen here.
    pub fn colours(&self) -> Colours {
        self.desk.borrow().settings().view.colors
    }

    /// Has light or dark colours from now on.
    pub fn wear(&mut self, scheme: Scheme) {
        if self.scheme.replace(scheme) != Some(scheme) {
            self.base_mut().set_theme(&theme(scheme));
        }
    }

    /// What the user has changed or wants, for the core.
    pub fn requests(&mut self) -> Vec<Request> {
        self.desk.borrow_mut().requests()
    }

    /// Whether the user has just been through the setup. The core knows it already.
    pub fn is_finished(&self) -> bool {
        self.is_finished && self.desk.borrow().is_set_up()
    }

    /// Opens the setup for those who need it, and the everyday pages for everyone else and afterwards.
    fn follow_setup(&mut self) {
        let desk = self.desk.borrow();
        if !desk.is_informed() {
            return;
        }
        let needs_setup = !desk.settings().set_up;
        self.is_finished |= self.is_setup && !needs_setup;
        if self.open.is_none() || self.is_setup && !needs_setup {
            self.is_setup = needs_setup;
            let page = if needs_setup { SETUP } else { EVERYDAY };
            self.chosen.set(page);
            self.buttons[page].clone().set_pressed_no_signal(true);
        }
    }

    fn turn_to(&mut self, chosen: usize) {
        for (number, page) in self.pages.iter().enumerate() {
            page.node().clone().set_visible(number == chosen);
        }
        self.scroll.set_v_scroll(0);
        let shows_riggy = PAGES[chosen].0 == AVATAR;
        self.stand.set_visible(shows_riggy);
        // Riggy is there only while someone sees it, since it needs memory and moves.
        if let Some(mut riggy) = self.riggy.take() {
            riggy.queue_free();
        }
        if shows_riggy {
            let riggy = self.preview.instantiate_as::<Preview>();
            self.stand.add_child(&riggy);
            let desk = self.desk.borrow();
            let mascot = &desk.settings().view.mascot;
            riggy.clone().bind_mut().turn_like(mascot);
            drop(desk);
            self.riggy = Some(riggy);
        }
    }

    /// Lets the ground of the settings shine on Riggy as the desktop does.
    fn light_riggy(&mut self, delta: f32) {
        let Some(riggy) = &self.riggy else {
            return;
        };
        let is_wanted = self.desk.borrow().settings().view.mascot.desktop_light;
        let ground = self.base().get_theme_stylebox("panel");
        let ground = ground.and_then(|ground| ground.try_cast::<StyleBoxFlat>().ok());
        let seen = ground
            .filter(|_| is_wanted)
            .map(|ground| SideLight::all_around(light_of(&ground)));
        let scheme = self.scheme.unwrap_or(Scheme::Dark);
        riggy.clone().bind_mut().take_light(scheme, seen, delta);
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
