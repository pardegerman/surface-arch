//! The frame every pop-up shares: a dark card with a yellow border and a
//! title bar, in the look of the rofi menus.
//!
//! Like rofi, the window is a transparent layer over the screen below the
//! bar with the card in the middle. Escape or a tap outside the card closes
//! it; the bar stays usable. (Not "close on focus loss": Hyprland's
//! follow_mouse moves the focus when the mouse merely crosses a window.)

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::prelude::*;
use gtk4::{cairo, gdk, glib, graphene, pango};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

const WIDTH: i32 = 400;

pub struct Popup {
    window: gtk4::Window,
    card: gtk4::Box,
    pub titlebar: gtk4::Box,
    pub title: gtk4::Label,
    pub body: gtk4::Box,
    timers: RefCell<Vec<glib::SourceId>>,
    closed: Cell<bool>,
    on_closed: RefCell<Vec<Box<dyn FnOnce()>>>,
    refreshes: Cell<u32>,
    /// Only the card takes input; see `set_card_only`.
    card_only: Cell<bool>,
}

impl Popup {
    pub fn new(title: &str) -> Rc<Self> {
        let window = gtk4::Window::new();
        window.add_css_class("quick-popup");
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        window.set_namespace(Some("quick-popup"));
        // The exclusive zone stays 0, which keeps the layer clear of the bar.
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }

        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(12)
            .width_request(WIDTH)
            .halign(gtk4::Align::Center)
            .valign(gtk4::Align::Center)
            .css_classes(["card"])
            .build();
        let titlebar = gtk4::Box::builder()
            .spacing(10)
            .css_classes(["titlebar"])
            .build();
        let title = label(title, &[]);
        title.set_hexpand(true);
        titlebar.append(&title);
        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        card.append(&titlebar);
        card.append(&body);
        window.set_child(Some(&card));

        let popup = Rc::new(Self {
            window,
            card,
            titlebar,
            title,
            body,
            timers: RefCell::default(),
            closed: Cell::new(false),
            on_closed: RefCell::default(),
            refreshes: Cell::new(0),
            card_only: Cell::new(false),
        });
        popup.close_on_escape();
        popup.close_on_press_outside();
        popup.keep_input_region();
        popup
    }

    fn close_on_escape(self: &Rc<Self>) {
        let keys = gtk4::EventControllerKey::new();
        keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let popup = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(popup) = popup.upgrade()
            {
                popup.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.window.add_controller(keys);
    }

    fn close_on_press_outside(self: &Rc<Self>) {
        let press = gtk4::GestureClick::builder().button(0).build(); // any button
        let popup = Rc::downgrade(self);
        press.connect_pressed(move |_, _, x, y| {
            let Some(popup) = popup.upgrade() else {
                return;
            };
            let point = graphene::Point::new(x as f32, y as f32);
            let inside = popup
                .card
                .compute_bounds(&popup.window)
                .is_some_and(|bounds| bounds.contains_point(&point));
            if !inside {
                popup.close();
            }
        });
        self.window.add_controller(press);
    }

    /// On: taps outside the card go through to what is below, instead of
    /// closing the pop-up. For the on-screen keyboard, on a lower layer.
    pub fn set_card_only(&self, on: bool) {
        self.card_only.set(on);
        self.window.queue_resize(); // the next layout applies it
    }

    /// Updates the input region after each layout, before the frame it
    /// belongs to is drawn, as the card's size follows its content.
    fn keep_input_region(self: &Rc<Self>) {
        let popup = Rc::downgrade(self);
        self.window.connect_realize(move |window| {
            let (Some(clock), popup) = (window.frame_clock(), popup.clone()) else {
                return;
            };
            let applied = Cell::new(None);
            clock.connect_local("layout", true, move |_| {
                let popup = popup.upgrade()?;
                let wanted = popup.card_only.get().then(|| popup.card_rectangle()).flatten();
                if applied.replace(wanted) != wanted
                    && let Some(surface) = popup.window.surface()
                {
                    let region = wanted.map(|r| cairo::Region::create_rectangle(&r));
                    surface.set_input_region(region.as_ref()); // None: everything
                }
                None
            });
        });
    }

    fn card_rectangle(&self) -> Option<cairo::RectangleInt> {
        let bounds = self.card.compute_bounds(&self.window)?;
        Some(cairo::RectangleInt::new(
            bounds.x() as i32,
            bounds.y() as i32,
            bounds.width().ceil() as i32,
            bounds.height().ceil() as i32,
        ))
    }

    /// Shows the pop-up, once its first content is in place.
    pub fn present(&self) {
        if !self.is_closed() && !self.window.is_visible() {
            self.window.present();
            self.unfocus();
        }
    }

    /// Leaves no button focused, with a ring that looks like a selection.
    /// Tab still walks through them.
    fn unfocus(&self) {
        GtkWindowExt::set_focus(&self.window, None::<&gtk4::Widget>);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    /// Starts a refresh: gather data, then check `is_current` before drawing,
    /// so that an older, slower refresh never overwrites a newer one.
    pub fn start_refresh(&self) -> u32 {
        self.refreshes.set(self.refreshes.get().wrapping_add(1));
        self.refreshes.get()
    }

    pub fn is_current(&self, refresh: u32) -> bool {
        !self.is_closed() && self.refreshes.get() == refresh
    }

    /// Empties the body, to be filled again.
    pub fn clear(&self) {
        self.unfocus(); // or the focus moves on to some other button
        remove_children(&self.body);
    }

    /// Runs `f` once, when the pop-up closes for whatever reason.
    pub fn connect_closed(&self, f: impl FnOnce() + 'static) {
        self.on_closed.borrow_mut().push(Box::new(f));
    }

    /// Runs `f` after a while, unless the pop-up has closed by then.
    pub fn after(self: &Rc<Self>, delay: Duration, f: impl FnOnce() + 'static) {
        let popup = Rc::downgrade(self);
        glib::timeout_add_local_once(delay, move || {
            if popup.upgrade().is_some_and(|popup| !popup.is_closed()) {
                f();
            }
        });
    }

    /// Repeats `f` until the pop-up closes.
    pub fn every(&self, interval: Duration, mut f: impl FnMut() + 'static) {
        let id = glib::timeout_add_local(interval, move || {
            f();
            glib::ControlFlow::Continue
        });
        self.timers.borrow_mut().push(id);
    }

    pub fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        for timer in self.timers.take() {
            timer.remove();
        }
        self.window.destroy();
        // The widgets' handlers hold the pop-up, which holds these boxes:
        // emptying them breaks the circle, so everything is freed.
        remove_children(&self.titlebar);
        remove_children(&self.body);
        for f in self.on_closed.take() {
            f();
        }
    }
}

fn remove_children(container: &gtk4::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

pub fn vbox(spacing: i32) -> gtk4::Box {
    gtk4::Box::new(gtk4::Orientation::Vertical, spacing)
}

pub fn hbox(spacing: i32) -> gtk4::Box {
    gtk4::Box::new(gtk4::Orientation::Horizontal, spacing)
}

/// A row whose children all get the same width.
pub fn even_row() -> gtk4::Box {
    gtk4::Box::builder().spacing(8).homogeneous(true).build()
}

/// A left-aligned label with CSS classes.
pub fn label(text: &str, classes: &[&str]) -> gtk4::Label {
    gtk4::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(classes.to_vec())
        .build()
}

pub fn centered(text: &str, classes: &[&str]) -> gtk4::Label {
    let label = label(text, classes);
    label.set_xalign(0.5);
    label
}

/// A label that takes the space left over and ends in "…" if that's too little.
pub fn elided(text: &str, classes: &[&str]) -> gtk4::Label {
    let label = label(text, classes);
    label.set_ellipsize(pango::EllipsizeMode::End);
    label.set_max_width_chars(1); // don't widen the card; hexpand gives the room
    label.set_hexpand(true);
    label
}

/// A label that takes the space left over and wraps.
pub fn wrapped(text: &str, classes: &[&str]) -> gtk4::Label {
    let label = label(text, classes);
    label.set_wrap(true);
    label.set_max_width_chars(1);
    label.set_hexpand(true);
    label
}

pub fn button(text: &str, classes: &[&str]) -> gtk4::Button {
    gtk4::Button::builder()
        .label(text)
        .css_classes(classes.to_vec())
        .valign(gtk4::Align::Center)
        .build()
}

/// `list` as it is, or scrolling and `height` tall if it's `long`.
pub fn scroll_if(long: bool, list: gtk4::Box, height: i32) -> gtk4::Widget {
    if !long {
        return list.upcast();
    }
    gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .min_content_height(height)
        .child(&list)
        .build()
        .upcast()
}

/// For sliders: hands values to `send` one at a time. Of those that arrive
/// meanwhile only the newest is kept, so the last one always gets sent.
pub fn latest_only(send: impl AsyncFn(i32) + 'static) -> impl Fn(i32) + 'static {
    let send = Rc::new(send);
    let wanted = Rc::new(Cell::new(None));
    let sending = Rc::new(Cell::new(false));
    move |value| {
        wanted.set(Some(value));
        if sending.replace(true) {
            return;
        }
        let (send, wanted, sending) = (send.clone(), wanted.clone(), sending.clone());
        glib::spawn_future_local(async move {
            while let Some(value) = wanted.take() {
                send(value).await;
            }
            sending.set(false);
        });
    }
}

/// A slider that can follow a value changed elsewhere (keyboard keys), but is
/// left alone while a finger or the mouse is on it and shortly after.
pub struct Slider {
    pub scale: gtk4::Scale,
    held: Rc<Cell<bool>>,
    last_used: Rc<Cell<Option<Instant>>>,
}

impl Slider {
    /// `on_change` runs only for changes made by the user on the slider.
    pub fn new(min: i32, max: i32, value: i32, on_change: impl Fn(i32) + 'static) -> Self {
        let scale =
            gtk4::Scale::with_range(gtk4::Orientation::Horizontal, min.into(), max.into(), 1.0);
        scale.set_draw_value(false);
        scale.set_hexpand(true);
        scale.set_value(value.into());

        let held = Rc::new(Cell::new(false));
        let last_used = Rc::new(Cell::new(None));

        // raw events: a click gesture would be cancelled by the scale's own
        // drag gesture, losing the release
        let events = gtk4::EventControllerLegacy::new();
        events.set_propagation_phase(gtk4::PropagationPhase::Capture);
        events.connect_event(glib::clone!(
            #[strong]
            held,
            #[strong]
            last_used,
            move |_, event| {
                use gdk::EventType::*;
                match event.event_type() {
                    ButtonPress | TouchBegin => held.set(true),
                    ButtonRelease | TouchEnd | TouchCancel => {
                        held.set(false);
                        last_used.set(Some(Instant::now()));
                    }
                    _ => {}
                }
                glib::Propagation::Proceed
            }
        ));
        scale.add_controller(events);

        let sent = Cell::new(value);
        scale.connect_change_value(glib::clone!(
            #[strong]
            last_used,
            move |_, _, value| {
                last_used.set(Some(Instant::now()));
                // GTK passes the raw position, also past the ends
                let value = (value.round() as i32).clamp(min, max);
                if sent.replace(value) != value {
                    on_change(value);
                }
                glib::Propagation::Proceed
            }
        ));
        Self { scale, held, last_used }
    }

    /// Shows a value set elsewhere; true if the slider moved.
    pub fn follow(&self, value: i32) -> bool {
        let in_use = self.held.get()
            || self
                .last_used
                .get()
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        if in_use || self.scale.value().round() as i32 == value {
            return false;
        }
        self.scale.set_value(value.into());
        true
    }
}

pub fn load_css() {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    gtk4::style_context_add_provider_for_display(
        &gdk::Display::default().expect("GTK is initialised"),
        &provider,
        gtk4::STYLE_PROVIDER_PRIORITY_USER,
    );
}
