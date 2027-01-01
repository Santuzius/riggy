//! The controls of a page. Each one shows a part of the settings and changes it at once; there is nothing to confirm. How they look is in `themes/`.

use std::cell::RefCell;
use std::rc::Rc;

use godot::classes::control::SizeFlags;
use godot::classes::text_server::AutowrapMode;
use godot::classes::{
    Button, CheckButton, ColorPickerButton, Control, HBoxContainer, HSeparator, HSlider, Label,
    LineEdit, OptionButton, PanelContainer, VBoxContainer,
};
use godot::global::HorizontalAlignment;
use godot::prelude::*;
use riggy_domain::look::Rgb;
use riggy_domain::settings::Settings;

use super::desk::Desk;

pub type SharedDesk = Rc<RefCell<Desk>>;

/// Brings a control up to date.
type Refresher = Box<dyn FnMut(&Desk)>;

/// Finds the part of the settings that a control is for.
pub type Part<T> = fn(&mut Settings) -> &mut T;

/// How wide the controls on the right are.
pub const CONTROL_WIDTH: f32 = 300.0;

pub struct Page {
    desk: SharedDesk,
    column: Gd<VBoxContainer>,
    /// The frame around rows that belong together.
    card: Option<Gd<VBoxContainer>>,
    /// The heading and the frame of the present group.
    group: Vec<Gd<Control>>,
    refreshers: Vec<Refresher>,
}

/// What a slider can be set to.
#[derive(Clone, Copy)]
pub struct Scale {
    pub from: f32,
    pub to: f32,
    pub step: f32,
    pub written: fn(f32) -> String,
}

impl Page {
    pub fn new(desk: SharedDesk) -> Self {
        let mut column = VBoxContainer::new_alloc();
        column.set_h_size_flags(SizeFlags::EXPAND_FILL);
        Self {
            desk,
            column,
            card: None,
            group: Vec::new(),
            refreshers: Vec::new(),
        }
    }

    pub fn node(&self) -> &Gd<VBoxContainer> {
        &self.column
    }

    pub fn desk(&self) -> SharedDesk {
        self.desk.clone()
    }

    pub fn refresh(&mut self, desk: &Desk) {
        for refresher in &mut self.refreshers {
            refresher(desk);
        }
    }

    /// Calls this whenever something has changed.
    pub fn keep_fresh(&mut self, refresher: impl FnMut(&Desk) + 'static) {
        self.refreshers.push(Box::new(refresher));
    }

    /// Begins a new group of rows.
    pub fn group(&mut self, title: &str) {
        let heading = label(title, "Heading");
        self.column.add_child(&heading);
        let mut frame = PanelContainer::new_alloc();
        frame.set_theme_type_variation("Card");
        let mut rows = VBoxContainer::new_alloc();
        rows.set_theme_type_variation("Rows");
        frame.add_child(&rows);
        self.column.add_child(&frame);
        self.card = Some(rows);
        self.group = vec![heading.upcast(), frame.upcast()];
    }

    /// Shows the present group only while this holds.
    pub fn group_while(&mut self, holds: impl Fn(&Desk) -> bool + 'static) {
        let mut group = self.group.clone();
        self.keep_fresh(move |desk| {
            let is_shown = holds(desk);
            for part in &mut group {
                part.set_visible(is_shown);
            }
        });
    }

    /// What is added from now on belongs to no group.
    pub fn end_group(&mut self) {
        self.card = None;
    }

    /// Adds something as wide as the page, to the present group if there is one.
    pub fn add(&mut self, node: &Gd<impl Inherits<Node>>) {
        let node = node.clone().upcast::<Node>();
        match &mut self.card {
            Some(card) => {
                if card.get_child_count() > 0 {
                    card.add_child(&HSeparator::new_alloc());
                }
                card.add_child(&node);
            }
            None => self.column.add_child(&node),
        }
    }

    /// Adds something that belongs to the row above it.
    pub fn add_below(&mut self, node: &Gd<impl Inherits<Node>>) {
        if let Some(card) = &mut self.card {
            card.add_child(node);
        }
    }

    /// Shows the row added last, with the line above it, only while this holds.
    pub fn only_while(&mut self, holds: impl Fn(&Desk) -> bool + 'static) {
        let Some(card) = &self.card else { return };
        let count = card.get_child_count();
        let mut parts: Vec<_> = (count - 2..count)
            .filter_map(|place| card.get_child(place))
            .filter_map(|part| part.try_cast::<Control>().ok())
            .collect();
        self.keep_fresh(move |desk| {
            let is_shown = holds(desk);
            for part in &mut parts {
                part.set_visible(is_shown);
            }
        });
    }

    /// Adds a [`row`].
    pub fn row(&mut self, name: &str, hint: &str, control: &Gd<impl Inherits<Control>>) {
        self.add(&row(name, hint, control));
    }

    pub fn switch(&mut self, name: &str, hint: &str, part: Part<bool>) {
        self.switch_for(
            name,
            hint,
            move |settings| *part(&mut settings.clone()),
            move |settings, on| *part(settings) = on,
        );
    }

    /// A switch for something that is not kept as yes or no.
    pub fn switch_for(
        &mut self,
        name: &str,
        hint: &str,
        read: impl Fn(&Settings) -> bool + 'static,
        write: impl Fn(&mut Settings, bool) + 'static,
    ) {
        let mut control = CheckButton::new_alloc();
        let desk = self.desk();
        control.signals().toggled().connect(move |on| {
            desk.borrow_mut().change(|settings| write(settings, on));
        });
        self.row(name, hint, &control);
        self.keep_fresh(move |desk| control.set_pressed_no_signal(read(desk.settings())));
    }

    pub fn slider(
        &mut self,
        name: &str,
        hint: &str,
        scale: Scale,
        part: impl Fn(&mut Settings) -> &mut f32 + Copy + 'static,
    ) {
        self.slider_for(
            name,
            hint,
            scale,
            move |settings| *part(settings),
            move |settings, value| *part(settings) = value,
        );
    }

    /// A slider for something that is no plain number.
    pub fn slider_for(
        &mut self,
        name: &str,
        hint: &str,
        scale: Scale,
        read: impl Fn(&mut Settings) -> f32 + 'static,
        write: impl Fn(&mut Settings, f32) + 'static,
    ) {
        let mut slider = HSlider::new_alloc();
        slider.set_min(scale.from.into());
        slider.set_max(scale.to.into());
        slider.set_step(scale.step.into());
        // The wheel is for the page.
        slider.set_scrollable(false);
        slider.set_h_size_flags(SizeFlags::EXPAND_FILL);
        slider.set_v_size_flags(SizeFlags::SHRINK_CENTER);
        let mut written = label("", "Value");
        written.set_custom_minimum_size(Vector2::new(64.0, 0.0));
        written.set_horizontal_alignment(HorizontalAlignment::RIGHT);
        let desk = self.desk();
        slider.signals().value_changed().connect(move |value| {
            let mut desk = desk.borrow_mut();
            desk.change(|settings| write(settings, value as f32));
        });
        let mut control = HBoxContainer::new_alloc();
        control.set_custom_minimum_size(Vector2::new(CONTROL_WIDTH, 0.0));
        control.add_child(&slider);
        control.add_child(&written);
        self.row(name, hint, &control);
        self.keep_fresh(move |desk| {
            let value = read(&mut desk.settings().clone());
            slider.set_value_no_signal(value.into());
            written.set_text(&(scale.written)(value));
        });
    }

    pub fn choice<T: Copy + PartialEq + 'static>(
        &mut self,
        name: &str,
        hint: &str,
        options: &'static [(&str, T)],
        part: impl Fn(&mut Settings) -> &mut T + Copy + 'static,
    ) -> Gd<OptionButton> {
        let mut control = option_button();
        for (written, _) in options {
            control.add_item(*written);
        }
        let desk = self.desk();
        control.signals().item_selected().connect(move |chosen| {
            let (_, value) = options[chosen as usize];
            desk.borrow_mut().change(|settings| *part(settings) = value);
        });
        self.row(name, hint, &control);
        let choice = control.clone();
        self.keep_fresh(move |desk| {
            let present = value(desk, part);
            let chosen = options.iter().position(|(_, value)| *value == present);
            control.select(chosen.map_or(-1, |number| number as i32));
        });
        choice
    }

    pub fn colour(&mut self, name: &str, hint: &str, part: Part<Rgb>) {
        self.colour_for(
            name,
            hint,
            move |settings| *part(&mut settings.clone()),
            move |settings, colour| *part(settings) = colour,
        );
    }

    /// The same for a colour that has no place of its own while it is the usual one.
    pub fn colour_for(
        &mut self,
        name: &str,
        hint: &str,
        read: impl Fn(&Settings) -> Rgb + 'static,
        write: impl Fn(&mut Settings, Rgb) + 'static,
    ) {
        let mut control = ColorPickerButton::new_alloc();
        control.set_edit_alpha(false);
        control.set_custom_minimum_size(Vector2::new(96.0, 34.0));
        if let Some(mut picker) = control.get_picker() {
            picker.set_sampler_visible(false);
            picker.set_modes_visible(false);
            picker.set_sliders_visible(false);
            picker.set_presets_visible(false);
        }
        let desk = self.desk();
        control.signals().color_changed().connect(move |colour| {
            desk.borrow_mut()
                .change(|settings| write(settings, written(colour)));
        });
        self.row(name, hint, &control);
        self.keep_fresh(move |desk| {
            let present = read(desk.settings());
            // The picker forgets the hue of a dark colour when it gets the same one again.
            if written(control.get_pick_color()) != present {
                let [r, g, b] = present.channels();
                control.set_pick_color(Color::from_rgb(r, g, b));
            }
        });
    }

    /// A field that counts once the user has finished it.
    pub fn text(&mut self, name: &str, hint: &str, placeholder: &str, part: Part<String>) {
        let mut control = field(placeholder);
        control.set_custom_minimum_size(Vector2::new(CONTROL_WIDTH, 0.0));
        let desk = self.desk();
        when_finished(&control, move |text| {
            desk.borrow_mut().change(|settings| *part(settings) = text);
        });
        self.row(name, hint, &control);
        self.keep_fresh(move |desk| {
            if !control.has_focus() {
                control.set_text(&value(desk, part));
            }
        });
    }

    pub fn button(
        &mut self,
        name: &str,
        hint: &str,
        written: &str,
        press: impl FnMut() + 'static,
    ) -> Gd<Button> {
        let control = button(written, press);
        self.row(name, hint, &control);
        control
    }
}

/// A name on the left, an explanation below it, and a control on the right.
pub fn row(name: &str, hint: &str, control: &Gd<impl Inherits<Control>>) -> Gd<HBoxContainer> {
    let mut names = VBoxContainer::new_alloc();
    names.set_h_size_flags(SizeFlags::EXPAND_FILL);
    names.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    names.set_theme_type_variation("Names");
    names.add_child(&label(name, "Name"));
    if !hint.is_empty() {
        names.add_child(&label(hint, "Hint"));
    }
    let mut control = control.clone().upcast::<Control>();
    control.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    let mut row = HBoxContainer::new_alloc();
    row.set_theme_type_variation("Row");
    row.add_child(&names);
    row.add_child(&control);
    row
}

fn value<T: Clone>(desk: &Desk, part: impl Fn(&mut Settings) -> &mut T) -> T {
    part(&mut desk.settings().clone()).clone()
}

fn written(colour: Color) -> Rgb {
    Rgb::of([colour.r, colour.g, colour.b])
}

pub fn label(text: &str, kind: &str) -> Gd<Label> {
    let mut label = Label::new_alloc();
    label.set_text(text);
    label.set_theme_type_variation(kind);
    if kind == "Hint" {
        label.set_autowrap_mode(AutowrapMode::WORD_SMART);
    }
    label
}

pub fn button(text: &str, press: impl FnMut() + 'static) -> Gd<Button> {
    let mut button = Button::new_alloc();
    button.set_text(text);
    button.signals().pressed().connect(press);
    button
}

pub fn option_button() -> Gd<OptionButton> {
    let mut control = OptionButton::new_alloc();
    control.set_custom_minimum_size(Vector2::new(200.0, 0.0));
    control
}

pub fn field(placeholder: &str) -> Gd<LineEdit> {
    let mut field = LineEdit::new_alloc();
    field.set_placeholder(placeholder);
    field
}

/// Hands over what is written in the field when the user presses Enter or goes elsewhere.
pub fn when_finished(field: &Gd<LineEdit>, take: impl FnMut(String) + 'static) {
    let take = Rc::new(RefCell::new(take));
    let taking = take.clone();
    field.signals().text_submitted().connect(move |text| {
        taking.borrow_mut()(text.to_string().trim().to_owned());
    });
    let left = field.clone();
    field.signals().focus_exited().connect(move || {
        take.borrow_mut()(left.get_text().to_string().trim().to_owned());
    });
}
