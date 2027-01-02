//! The settings for the user: a menu of sections with their pages as tabs, shown in a window of its own. The panel holds no rules: it shows what the core reports and asks for changes. Its frame is in `godot/settings/`, its style in `godot/themes/`.

mod desk;
mod entries;
mod pages;
mod preview;
mod rows;
mod setup;
mod window;

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use godot::classes::{
    Button, ButtonGroup, Control, HFlowContainer, IPanelContainer, Label, MarginContainer,
    PanelContainer, ScrollContainer, StyleBoxFlat, VBoxContainer,
};
use godot::global::HorizontalAlignment;
use godot::prelude::*;
use riggy_domain::light::SideLight;
use riggy_domain::messages::{Event, Request};
use riggy_domain::screens::{Area, Scheme, Screen};
use riggy_domain::settings::Colours;

use self::pages::{Section, Tab, sections};
use self::preview::Preview;
use self::rows::SharedDesk;
use self::setup::SetupPanel;
use crate::avatar::light_of;
use crate::themes::theme;

/// How long a complaint can be read.
const COMPLAINT: Duration = Duration::from_secs(12);

#[derive(GodotClass)]
#[class(base = PanelContainer, init)]
pub struct SettingsPanel {
    base: Base<PanelContainer>,
    /// Where the buttons of the menu, the tabs, Riggy and the pages belong.
    #[export]
    menu: OnEditor<Gd<VBoxContainer>>,
    #[export]
    tabs: OnEditor<Gd<MarginContainer>>,
    #[export]
    stand: OnEditor<Gd<MarginContainer>>,
    #[export]
    scroll: OnEditor<Gd<ScrollContainer>>,
    #[export]
    column: OnEditor<Gd<MarginContainer>>,
    /// What has gone wrong, on the pages and in the setup.
    #[export]
    troubles: Array<Gd<Label>>,
    /// The menu with the pages, which the setup takes the place of while it is open.
    #[export]
    whole: OnEditor<Gd<Control>>,
    #[export]
    setup: OnEditor<Gd<SetupPanel>>,
    /// Shows Riggy as it is dressed.
    #[export]
    preview: OnEditor<Gd<PackedScene>>,
    desk: SharedDesk,
    sections: Vec<Section>,
    /// The buttons of the menu.
    buttons: Vec<Gd<Button>>,
    /// The tabs of each section; none for one with a single page.
    rows: Vec<Option<Gd<HFlowContainer>>>,
    /// The section the user has chosen, and the tab that is open in each.
    chosen: Rc<Cell<usize>>,
    chosen_tabs: Vec<Rc<Cell<usize>>>,
    /// The section and the tab that are open.
    open: Option<(usize, usize)>,
    riggy: Option<Gd<Preview>>,
    complained: Option<Instant>,
    /// None while it has the colours of the scene.
    scheme: Option<Scheme>,
}

#[godot_api]
impl IPanelContainer for SettingsPanel {
    fn ready(&mut self) {
        self.setup.bind_mut().begin(&self.desk);
        let group = ButtonGroup::new_gd();
        for (number, mut section) in sections(&self.desk).into_iter().enumerate() {
            let button = choosing(section.name, "PageButton", &group, number, &self.chosen);
            self.menu.add_child(&button);
            self.buttons.push(button);

            let tab = Rc::new(Cell::new(0));
            let row = (section.tabs.len() > 1).then(|| tab_row(&section, &tab));
            if let Some(row) = &row {
                self.tabs.add_child(row);
            }
            self.rows.push(row);
            self.chosen_tabs.push(tab);

            for Tab { page, .. } in &mut section.tabs {
                page.node().clone().hide();
                self.column.add_child(page.node());
                page.refresh(&self.desk.borrow());
            }
            self.sections.push(section);
        }
    }

    fn process(&mut self, delta: f64) {
        let stale = self.desk.borrow_mut().is_stale();
        if self.open.is_none() {
            if !self.desk.borrow().is_informed() {
                return;
            }
            self.buttons[0].set_pressed_no_signal(true);
        }
        let is_setting_up = self.desk.borrow().is_setting_up();
        self.whole.set_visible(!is_setting_up);
        self.setup.set_visible(is_setting_up);
        self.setup.bind_mut().keep_fresh(stale);
        if stale {
            self.offer_tabs();
        }
        let section = self.chosen.get();
        let chosen = (section, self.chosen_tabs[section].get());
        let turned = self.open.replace(chosen) != Some(chosen);
        if turned {
            self.turn_to(chosen);
        }
        if stale || turned {
            let tabs = self
                .sections
                .iter_mut()
                .flat_map(|section| &mut section.tabs);
            for Tab { page, .. } in tabs {
                page.refresh(&self.desk.borrow());
            }
        }
        if (stale || turned)
            && let Some(riggy) = &mut self.riggy
            && let Some(agent) = self.sections[chosen.0].tabs[chosen.1].riggy
        {
            let desk = self.desk.borrow();
            let look = desk.settings().view.look_of(agent);
            riggy.bind_mut().dress(&look);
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

    /// Where the window is, so that the setup can put the Riggies beside it.
    pub fn stand_in(&mut self, window: Area, screens: &[Screen]) {
        self.setup.bind_mut().stand_in(window, screens);
    }

    /// Shows the tabs of those agents that the user works with, or of all if they have chosen none.
    fn offer_tabs(&mut self) {
        let used = self.desk.borrow().settings().agents.used.clone();
        for (number, section) in self.sections.iter().enumerate() {
            let Some(row) = &self.rows[number] else {
                continue;
            };
            let is_there = |tab: &Tab| {
                let mut agents = tab.agent.iter();
                used.is_empty() || agents.all(|agent| used.contains(agent))
            };
            let buttons = row.get_children();
            for (tab, button) in section.tabs.iter().zip(buttons.iter_shared()) {
                button.cast::<Button>().set_visible(is_there(tab));
            }
            let chosen = &self.chosen_tabs[number];
            if !is_there(&section.tabs[chosen.get()])
                && let Some(first) = section.tabs.iter().position(is_there)
            {
                chosen.set(first);
                buttons
                    .at(first)
                    .cast::<Button>()
                    .set_pressed_no_signal(true);
            }
        }
    }

    fn turn_to(&mut self, chosen: (usize, usize)) {
        for (number, section) in self.sections.iter().enumerate() {
            for (tab, Tab { page, .. }) in section.tabs.iter().enumerate() {
                page.node().clone().set_visible((number, tab) == chosen);
            }
        }
        for (number, row) in self.rows.iter_mut().enumerate() {
            if let Some(row) = row {
                row.set_visible(number == chosen.0);
            }
        }
        self.tabs.set_visible(self.rows[chosen.0].is_some());
        self.scroll.set_v_scroll(0);
        // Riggy is there only while someone sees it, since it needs memory and moves.
        let shows_riggy = self.sections[chosen.0].tabs[chosen.1].riggy.is_some();
        self.stand.set_visible(shows_riggy);
        if !shows_riggy {
            if let Some(mut riggy) = self.riggy.take() {
                riggy.queue_free();
            }
        } else if self.riggy.is_none() {
            let riggy = self.preview.instantiate_as::<Preview>();
            self.stand.add_child(&riggy);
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
            for mut label in self.troubles.iter_shared() {
                label.set_text(&trouble);
                label.show();
            }
            self.complained = Some(Instant::now());
        } else if self
            .complained
            .is_some_and(|time| time.elapsed() > COMPLAINT)
        {
            for mut label in self.troubles.iter_shared() {
                label.hide();
            }
            self.complained = None;
        }
    }
}

/// The tabs of this section, of which the first is open.
fn tab_row(section: &Section, chosen: &Rc<Cell<usize>>) -> Gd<HFlowContainer> {
    let mut row = HFlowContainer::new_alloc();
    row.hide();
    let group = ButtonGroup::new_gd();
    for (number, tab) in section.tabs.iter().enumerate() {
        let mut button = choosing(tab.name, "TabButton", &group, number, chosen);
        button.set_pressed_no_signal(number == 0);
        row.add_child(&button);
    }
    row
}

/// A button that stays pressed until another one of its group is, and that sets `chosen` to its number.
fn choosing(
    name: &str,
    kind: &str,
    group: &Gd<ButtonGroup>,
    number: usize,
    chosen: &Rc<Cell<usize>>,
) -> Gd<Button> {
    let mut button = Button::new_alloc();
    button.set_text(name);
    button.set_theme_type_variation(kind);
    button.set_text_alignment(HorizontalAlignment::LEFT);
    button.set_toggle_mode(true);
    button.set_button_group(group);
    let chosen = chosen.clone();
    button
        .signals()
        .pressed()
        .connect(move || chosen.set(number));
    button
}
