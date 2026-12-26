//! Wi-Fi: networks in range as rows; tap to connect (a password field opens
//! in place when needed). The connected network has Sign-in page /
//! Disconnect / Forget. A new network asks whether to join automatically
//! next time (until answered: no). "Saved networks…" lists auto-join, Keep
//! and Forget per network. The iwd side is in iwd.rs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;

use crate::command;
use crate::dbus::reason;
use crate::iwd::{self, ConnectError, KnownNetwork, Network, State};
use crate::popup::{Popup, button, centered, elided, even_row, hbox, label, scroll_if, vbox, wrapped};
use crate::power::cover_attached;

const MAX_NETWORKS: usize = 12;
/// How often to look whether the scan is done, and how many times.
const SCAN_CHECK: Duration = Duration::from_millis(1500);
const SCAN_CHECKS: usize = 8;

struct View {
    popup: Rc<Popup>,
    switch: gtk4::Switch,
    /// Whether the radio is on, as far as the switch knows.
    powered: Cell<bool>,
    saved: Cell<bool>,
    /// The network with an open password field.
    expanded: RefCell<Option<String>>,
    /// The new network to ask about: its saved path, and name.
    ask: RefCell<Option<(String, String)>>,
    status: RefCell<(String, &'static str)>,
    keyboard_shown: Cell<bool>,
    busy: Cell<bool>,
}

pub fn open() -> Rc<Popup> {
    let popup = Popup::new("Wi-Fi");
    let switch = gtk4::Switch::builder().valign(gtk4::Align::Center).build();
    popup.titlebar.append(&switch);
    let view = Rc::new(View {
        popup: popup.clone(),
        switch,
        powered: Cell::new(false),
        saved: Cell::new(false),
        expanded: RefCell::default(),
        ask: RefCell::default(),
        status: RefCell::new((String::new(), "status")),
        keyboard_shown: Cell::new(false),
        busy: Cell::new(false),
    });
    view.switch.connect_active_notify(glib::clone!(
        #[strong]
        view,
        move |switch| view.switched(switch.is_active())
    ));
    popup.connect_closed(glib::clone!(
        #[strong]
        view,
        move || view.hide_keyboard()
    ));
    view.refresh();
    view.scan();
    popup
}

fn signal_icon(signal: i16) -> &'static str {
    match signal / 100 {
        -59.. => "󰤨",
        -66.. => "󰤥",
        -74.. => "󰤢",
        _ => "󰤟",
    }
}

impl View {
    fn say(&self, text: impl Into<String>) {
        self.status.replace((text.into(), "status"));
    }

    fn say_error(&self, text: impl Into<String>) {
        self.status.replace((text.into(), "error"));
    }

    /// Runs something, reports an error if it fails, and refreshes.
    fn act(self: &Rc<Self>, action: impl Future<Output = Result<(), glib::Error>> + 'static) {
        let view = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = action.await {
                view.say_error(format!("That didn't work: {}", reason(&err)));
            }
            view.refresh();
        });
    }

    /// Scans, and shows the result once it's there.
    fn scan(self: &Rc<Self>) {
        let view = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(state) = State::read().await {
                state.scan().await;
            }
            for _ in 0..SCAN_CHECKS {
                glib::timeout_future(SCAN_CHECK).await;
                if view.popup.is_closed() {
                    return;
                }
                let Ok(state) = State::read().await else {
                    return;
                };
                let in_use =
                    view.saved.get() || view.busy.get() || view.expanded.borrow().is_some();
                if !in_use && state.powered && !state.scanning {
                    view.refresh();
                    return;
                }
            }
        });
    }

    // ------------------------------------------------------------ views

    fn refresh(self: &Rc<Self>) {
        if self.popup.is_closed() {
            return;
        }
        let view = self.clone();
        let refresh = self.popup.start_refresh();
        glib::spawn_future_local(async move {
            let state = State::read().await;
            if view.popup.is_current(refresh) {
                view.show(state);
                view.popup.present();
            }
        });
    }

    fn show(self: &Rc<Self>, state: Result<State, glib::Error>) {
        self.popup.clear();
        let state = match state {
            Ok(state) => state,
            Err(err) => {
                let text = format!("iwd doesn't answer: {}", reason(&err));
                self.popup.body.append(&wrapped(&text, &["error"]));
                return;
            }
        };
        self.powered.set(state.powered);
        self.switch.set_active(state.powered);
        self.switch.set_visible(!self.saved.get());
        if self.saved.get() {
            self.popup.title.set_text("Saved networks");
            self.show_saved(&state);
        } else {
            self.popup.title.set_text("Wi-Fi");
            self.show_networks(&state);
        }
    }

    fn show_networks(self: &Rc<Self>, state: &State) {
        let body = &self.popup.body;
        if !state.powered {
            body.append(&centered("Wi-Fi is off", &["status"]));
            let status = self.status.borrow();
            if status.1 == "error" {
                body.append(&wrapped(&status.0, &["error"]));
            }
            return;
        }
        let networks = &state.networks[..state.networks.len().min(MAX_NETWORKS)];
        let list = vbox(6);
        for network in networks {
            list.append(&self.network_row(network));
        }
        if networks.is_empty() {
            list.append(&centered("Looking for networks…", &["status"]));
        }
        body.append(&scroll_if(networks.len() > 6, list, 6 * 52));

        if let Some((known, name)) = &*self.ask.borrow() {
            body.append(&self.question(known, name));
        }
        body.append(&self.footer("Saved networks…", |view| {
            view.saved.set(true);
            view.expanded.take();
            view.hide_keyboard();
            view.say(format!("Unused for {} days: forgotten unless kept", iwd::FORGET_DAYS));
        }));
    }

    /// The status line, and a link that changes the view.
    fn footer(self: &Rc<Self>, link: &str, follow: fn(&Self)) -> gtk4::Box {
        let row = hbox(8);
        let (text, class) = &*self.status.borrow();
        row.append(&wrapped(text, &[class]));
        let link = button(link, &["flat"]);
        link.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |_| {
                follow(&view);
                view.refresh();
            }
        ));
        row.append(&link);
        row
    }

    fn question(self: &Rc<Self>, known: &str, name: &str) -> gtk4::Box {
        let answers = even_row();
        for (text, on) in [("Yes", true), ("No", false)] {
            let answer = button(text, &["small"]);
            let known = known.to_owned();
            answer.connect_clicked(glib::clone!(
                #[strong(rename_to = view)]
                self,
                move |_| {
                    view.ask.take();
                    view.say(if on { "Will join automatically" } else { "Only when you choose it" });
                    let known = known.clone();
                    view.act(async move { iwd::set_auto_connect(&known, on).await });
                }
            ));
            answers.append(&answer);
        }
        let question = vbox(6);
        question.append(&wrapped(&format!("Join “{name}” automatically next time?"), &[]));
        question.append(&answers);
        question
    }

    fn network_row(self: &Rc<Self>, network: &Network) -> gtk4::Box {
        let content = hbox(10);
        content.append(&label(signal_icon(network.signal), &["icon"]));
        content.append(&elided(&network.name, &[]));
        let tag = match network.security.as_str() {
            _ if network.connected => "connected",
            _ if network.known.is_some() => "saved",
            "open" => "open",
            "8021x" => "enterprise",
            _ => "",
        };
        if !tag.is_empty() {
            content.append(&label(tag, &["dim"]));
        }
        let main = gtk4::Button::builder()
            .child(&content)
            .css_classes(["network"])
            .build();
        main.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong]
            network,
            move |_| view.tapped(&network)
        ));
        let row = vbox(6);
        row.append(&main);
        if network.connected {
            main.add_css_class("current");
            row.append(&self.connected_actions(network));
        } else if self.expanded.borrow().as_ref() == Some(&network.path) {
            row.append(&self.password_field(network));
        }
        row
    }

    fn connected_actions(self: &Rc<Self>, network: &Network) -> gtk4::Box {
        let sign_in = button("Sign-in page", &["small"]);
        sign_in.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |_| {
                iwd::open_portal();
                view.popup.close();
            }
        ));
        let disconnect = button("Disconnect", &["small"]);
        disconnect.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong(rename_to = name)]
            network.name,
            move |_| {
                view.say(format!("Disconnected from {name}"));
                view.act(async { State::read().await?.disconnect().await });
            }
        ));
        let forget = button("Forget", &["small", "danger"]);
        forget.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong]
            network,
            move |_| {
                if let Some(known) = network.known.clone() {
                    view.say(format!("Forgot {}", network.name));
                    view.ask.take();
                    view.act(async move { iwd::forget(&known).await });
                }
            }
        ));
        let actions = even_row();
        for button in [sign_in, disconnect, forget] {
            actions.append(&button);
        }
        actions
    }

    fn password_field(self: &Rc<Self>, network: &Network) -> gtk4::Box {
        let entry = gtk4::PasswordEntry::builder()
            .placeholder_text("Password")
            .show_peek_icon(true)
            .hexpand(true)
            .build();
        let connect = button("Connect", &["small", "on"]);
        entry.connect_activate(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong]
            network,
            move |entry| view.connect(&network, Some(entry.text().into()))
        ));
        connect.connect_clicked(glib::clone!(
            #[weak]
            entry,
            move |_| entry.emit_activate()
        ));
        glib::idle_add_local_once(glib::clone!(
            #[weak]
            entry,
            move || {
                entry.grab_focus();
            }
        ));
        let row = hbox(8);
        row.append(&entry);
        row.append(&connect);
        row
    }

    fn show_saved(self: &Rc<Self>, state: &State) {
        let kept = iwd::kept().unwrap_or_default();
        let list = vbox(12);
        for known in &state.known {
            list.append(&self.saved_row(known, kept.contains(known.name.trim())));
        }
        if state.known.is_empty() {
            list.append(&centered("No saved networks", &["status"]));
        }
        self.popup.body.append(&scroll_if(state.known.len() > 4, list, 4 * 72));
        self.popup.body.append(&self.footer("Back", |view| {
            view.saved.set(false);
            view.say("");
        }));
    }

    fn saved_row(self: &Rc<Self>, known: &KnownNetwork, kept: bool) -> gtk4::Box {
        let top = hbox(8);
        top.append(&elided(&known.name, &[]));
        let used = format!("used {}", iwd::ago(known.last_connected.as_ref()));
        top.append(&label(&used, &["dim"]));

        let toggle = |text: &str, on: bool| {
            let text = if on { format!("󰄬 {text}") } else { text.to_owned() };
            button(&text, if on { &["small", "on"] } else { &["small"] })
        };
        let auto_join = toggle("Auto-join", known.auto_connect);
        auto_join.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong]
            known,
            move |_| {
                let known = known.clone();
                let on = !known.auto_connect;
                view.act(async move { iwd::set_auto_connect(&known.path, on).await });
            }
        ));
        let keep = toggle("Keep", kept);
        keep.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong(rename_to = name)]
            known.name,
            move |_| {
                if let Err(err) = iwd::set_kept(&name, !kept) {
                    view.say_error(format!("Couldn't save that: {err}"));
                }
                view.refresh();
            }
        ));
        let forget = button("Forget", &["small", "danger"]);
        forget.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong(rename_to = path)]
            known.path,
            move |_| {
                let path = path.clone();
                view.act(async move { iwd::forget(&path).await });
            }
        ));
        let actions = even_row();
        for button in [auto_join, keep, forget] {
            actions.append(&button);
        }
        let row = vbox(6);
        row.append(&top);
        row.append(&actions);
        row
    }

    // ------------------------------------------------------------ actions

    fn switched(self: &Rc<Self>, on: bool) {
        if on == self.powered.replace(on) {
            return; // moved by a refresh, not by the user
        }
        self.say("");
        self.expanded.take();
        self.hide_keyboard();
        let view = self.clone();
        self.act(async move {
            State::read().await?.set_powered(on).await?;
            if on {
                // the station needs a moment before it can scan
                view.popup.after(SCAN_CHECK, {
                    let view = view.clone();
                    move || view.scan()
                });
            }
            Ok(())
        });
    }

    fn tapped(self: &Rc<Self>, network: &Network) {
        if network.connected || self.busy.get() {
            return;
        }
        if network.known.is_some() || network.security == "open" {
            self.connect(network, None);
            return;
        }
        if network.security == "8021x" {
            self.say_error("Enterprise network: needs a one-time setup file (ask Claude)");
        } else if self.expanded.borrow().as_ref() == Some(&network.path) {
            self.expanded.take();
            self.hide_keyboard();
        } else {
            self.expanded.replace(Some(network.path.clone()));
            if !cover_attached() {
                self.show_keyboard();
            }
        }
        self.refresh();
    }

    fn connect(self: &Rc<Self>, network: &Network, password: Option<String>) {
        if self.busy.replace(true) {
            return;
        }
        self.say(format!("Connecting to {}…", network.name));
        self.refresh();
        let (view, network) = (self.clone(), network.clone());
        glib::spawn_future_local(async move {
            let result = iwd::connect(&network.path, password).await;
            view.busy.set(false);
            match result {
                Ok(()) => view.connected(&network).await,
                Err(ConnectError::Password) => view.say_error("Wrong password?"),
                Err(ConnectError::Other(reason)) => {
                    view.say_error(format!("Couldn't connect: {reason}"));
                }
            }
            view.refresh();
        });
    }

    /// These steps also run if the pop-up has been closed meanwhile.
    async fn connected(&self, network: &Network) {
        let name = network.name.clone();
        glib::spawn_future_local(async move { iwd::check_internet(&name).await });
        self.expanded.take();
        self.hide_keyboard();
        self.say(format!("Connected to {}. Checking internet…", network.name));
        if network.known.is_none()
            && let Ok(state) = State::read().await
            && let Some(known) = state.known.into_iter().find(|known| known.name == network.name)
        {
            // until the question is answered
            if let Err(err) = iwd::set_auto_connect(&known.path, false).await {
                eprintln!("can't turn off auto-join: {err}");
            }
            self.ask.replace(Some((known.path, known.name)));
        }
    }

    // ------------------------------------------------------------ on-screen keyboard

    fn show_keyboard(&self) {
        if !self.keyboard_shown.replace(true) {
            command::spawn(&["pkill", "--signal", "USR2", "-x", "wvkbd-mobintl"]);
            self.popup.set_card_only(true);
        }
    }

    fn hide_keyboard(&self) {
        if self.keyboard_shown.replace(false) {
            command::spawn(&["pkill", "--signal", "USR1", "-x", "wvkbd-mobintl"]);
            self.popup.set_card_only(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_icons() {
        let icons = [-5000, -6000, -6700, -7500].map(signal_icon);
        assert_eq!(icons, ["󰤨", "󰤥", "󰤢", "󰤟"]);
    }
}
