//! Bluetooth, through BlueZ: an on/off switch (radio block and adapter
//! power), paired devices (tap to connect or disconnect, battery level,
//! forget) and "Add a device…": a 20 s search; tapping a device pairs,
//! trusts and connects it.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib};

use crate::command;
use crate::dbus::{Object, managed_objects, reason, system_bus};
use crate::popup::{Popup, button, centered, elided, hbox, label, wrapped};

const SERVICE: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const SEARCH: Duration = Duration::from_secs(20);
const MAX_NEW: usize = 5;
/// Connecting and pairing wait for the device.
const SLOW_MS: i32 = 40_000;

fn object(path: &str, interface: &'static str) -> Object {
    Object { service: SERVICE, path: path.to_owned().into(), interface }
}

// ---------------------------------------------------------------- BlueZ

#[derive(Debug, Clone, PartialEq)]
struct Device {
    path: String,
    name: String,
    icon: &'static str,
    paired: bool,
    connected: bool,
    battery: Option<u8>,
    /// Signal strength, while in range
    rssi: Option<i16>,
}

#[derive(Default)]
struct State {
    adapter: Option<String>,
    powered: bool,
    devices: Vec<Device>,
}

fn icon(kind: &str) -> &'static str {
    match kind {
        "audio-headset" | "audio-headphones" => "󰋋",
        "audio-card" => "󰓃",
        "input-keyboard" => "󰌌",
        "input-mouse" => "󰍽",
        "input-gaming" => "󰊴",
        "input-tablet" => "󰓶",
        "phone" => "󰏲",
        "computer" => "󰟀",
        _ => "󰂯",
    }
}

impl State {
    /// Empty if bluetoothd isn't running.
    async fn read() -> Self {
        let mut state = Self::default();
        for (path, interfaces) in managed_objects(SERVICE, "/").await.unwrap_or_default() {
            if let Some(adapter) = interfaces.get(ADAPTER)
                && state.adapter.is_none()
            {
                state.powered = adapter.get("Powered").unwrap_or(false) && !radio_blocked();
                state.adapter = Some(path.clone());
            }
            // without a name: beacons and the like
            if let Some(device) = interfaces.get(DEVICE)
                && let Some(name) = device.get::<String>("Name").filter(|name| !name.is_empty())
            {
                state.devices.push(Device {
                    name: device.get("Alias").unwrap_or(name),
                    icon: icon(&device.get::<String>("Icon").unwrap_or_default()),
                    paired: device.get("Paired").unwrap_or(false),
                    connected: device.get("Connected").unwrap_or(false),
                    battery: interfaces
                        .get("org.bluez.Battery1")
                        .and_then(|battery| battery.get("Percentage")),
                    rssi: device.get("RSSI"),
                    path,
                });
            }
        }
        state
    }

    /// Paired devices: connected ones first, then by name.
    fn paired(&self) -> Vec<&Device> {
        let mut devices: Vec<_> = self.devices.iter().filter(|d| d.paired).collect();
        devices.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
        devices
    }

    /// Devices found by the search, the nearest first.
    fn found(&self) -> Vec<&Device> {
        let new = |d: &&Device| !d.paired && d.rssi.is_some();
        let mut devices: Vec<_> = self.devices.iter().filter(new).collect();
        devices.sort_by_key(|d| std::cmp::Reverse(d.rssi));
        devices.truncate(MAX_NEW);
        devices
    }

    /// What a change is judged by: signal strengths vary all the time.
    fn without_signals(&self) -> (bool, Vec<Device>) {
        let devices = self.devices.iter().cloned();
        (self.powered, devices.map(|d| Device { rssi: d.rssi.map(|_| 0), ..d }).collect())
    }
}

fn radio_blocked() -> bool {
    let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
    std::fs::read_dir("/sys/class/rfkill")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .any(|dir| {
            read(&dir.join("type")).trim() == "bluetooth" && read(&dir.join("soft")).trim() == "1"
        })
}

/// On: lifts the radio block, then powers the adapter. Off: both back.
async fn set_power(on: bool) -> Result<(), glib::Error> {
    if on {
        command::run(&["rfkill", "unblock", "bluetooth"]).await;
    }
    let mut result = Ok(());
    for _ in 0..20 {
        // the adapter may take a moment to come back after unblocking
        if let Some(adapter) = State::read().await.adapter {
            result = object(&adapter, ADAPTER).set_property("Powered", on).await;
            break;
        }
        if !on {
            break;
        }
        glib::timeout_future(Duration::from_millis(100)).await;
    }
    if !on {
        command::run(&["rfkill", "block", "bluetooth"]).await;
    }
    result
}

// ---------------------------------------------------------------- pairing

const AGENT_PATH: &str = "/surfacearch/bluetooth/agent";
const AGENT_XML: &str = r#"<node><interface name="org.bluez.Agent1">
  <method name="Release"/>
  <method name="RequestPinCode"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
  <method name="DisplayPinCode"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
  <method name="RequestPasskey"><arg type="o" direction="in"/><arg type="u" direction="out"/></method>
  <method name="DisplayPasskey"><arg type="o" direction="in"/><arg type="u" direction="in"/><arg type="q" direction="in"/></method>
  <method name="RequestConfirmation"><arg type="o" direction="in"/><arg type="u" direction="in"/></method>
  <method name="RequestAuthorization"><arg type="o" direction="in"/></method>
  <method name="AuthorizeService"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
  <method name="Cancel"/>
</interface></node>"#;

/// Pairs with "just works", what earbuds and headsets use: an agent without
/// input or output, registered only for this attempt.
async fn pair(device: &str) -> Result<(), glib::Error> {
    let bus = system_bus().await?;
    let interface = gio::DBusNodeInfo::for_xml(AGENT_XML)
        .ok()
        .and_then(|node| node.lookup_interface("org.bluez.Agent1"))
        .expect("the agent's XML is valid");
    let agent = bus
        .register_object(AGENT_PATH, &interface)
        .method_call(|_, _, _, _, method, _, invocation| match method {
            "RequestPinCode" => invocation.return_value(Some(&("0000",).to_variant())), // old headsets
            "RequestPasskey" => invocation.return_value(Some(&(0u32,).to_variant())),
            _ => invocation.return_value(None), // confirm, authorize: the user tapped it
        })
        .build()?;
    let manager = object("/org/bluez", "org.bluez.AgentManager1");
    let path = glib::variant::ObjectPath::try_from(AGENT_PATH.to_owned()).expect("a valid path");
    let _ = manager
        .method("RegisterAgent", (path.clone(), "NoInputNoOutput").to_variant())
        .await;
    let result = object(device, DEVICE).slow_method("Pair", SLOW_MS).await;
    let _ = manager.method("UnregisterAgent", (path,).to_variant()).await;
    let _ = bus.unregister_object(agent);
    match result {
        Err(err) if err.message().contains("Already") => Ok(()),
        result => result,
    }
}

// ---------------------------------------------------------------- the pop-up

struct View {
    popup: Rc<Popup>,
    switch: gtk4::Switch,
    /// Whether Bluetooth is on, as far as the switch knows.
    powered: Cell<bool>,
    /// Switching takes a moment; changes on the way are not shown.
    switching: Cell<bool>,
    /// The number of the running search, if any.
    searching: Cell<Option<u32>>,
    searches: Cell<u32>,
    /// The device being worked on.
    busy: RefCell<Option<String>>,
    status: RefCell<(String, &'static str)>,
    shown: RefCell<Option<(bool, Vec<Device>)>>,
    /// A check is on its way: one per burst of signals.
    pending: Cell<bool>,
}

pub fn open() -> Rc<Popup> {
    let popup = Popup::new("Bluetooth");
    let switch = gtk4::Switch::builder().valign(gtk4::Align::Center).build();
    popup.titlebar.append(&switch);
    let view = Rc::new(View {
        popup: popup.clone(),
        switch,
        powered: Cell::new(false),
        switching: Cell::new(false),
        searching: Cell::new(None),
        searches: Cell::new(0),
        busy: RefCell::default(),
        status: RefCell::new((String::new(), "status")),
        shown: RefCell::default(),
        pending: Cell::new(false),
    });
    view.switch.connect_active_notify(glib::clone!(
        #[strong]
        view,
        move |switch| view.switched(switch.is_active())
    ));
    popup.connect_closed(glib::clone!(
        #[strong]
        view,
        move || view.stop_search()
    ));
    view.refresh();
    view.follow_signals();
    popup
}

impl View {
    fn say(&self, text: impl Into<String>) {
        self.status.replace((text.into(), "status"));
    }

    fn say_error(&self, text: impl Into<String>) {
        self.status.replace((text.into(), "error"));
    }

    fn follow_signals(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let popup = self.popup.clone();
        glib::spawn_future_local(async move {
            let Ok(bus) = system_bus().await else { return };
            let subscription = bus.subscribe_to_signal(
                Some(SERVICE),
                None,
                None,
                None,
                None,
                gio::DBusSignalFlags::NONE,
                move |_| {
                    if let Some(view) = weak.upgrade() {
                        view.check_soon();
                    }
                },
            );
            if !popup.is_closed() {
                popup.connect_closed(move || drop(subscription));
            }
        });
    }

    fn check_soon(self: &Rc<Self>) {
        if self.pending.replace(true) {
            return;
        }
        let view = self.clone();
        self.popup.after(Duration::from_millis(400), move || {
            view.pending.set(false);
            glib::spawn_future_local(async move {
                let state = State::read().await.without_signals();
                if !view.switching.get() && view.shown.borrow().as_ref() != Some(&state) {
                    view.refresh();
                }
            });
        });
    }

    // ------------------------------------------------------------ view

    fn refresh(self: &Rc<Self>) {
        if self.popup.is_closed() {
            return;
        }
        let view = self.clone();
        let refresh = self.popup.start_refresh();
        glib::spawn_future_local(async move {
            let state = State::read().await;
            if view.popup.is_current(refresh) && !view.switching.get() {
                view.show(&state);
                view.popup.present();
            }
        });
    }

    fn show(self: &Rc<Self>, state: &State) {
        self.shown.replace(Some(state.without_signals()));
        self.powered.set(state.powered);
        self.switch.set_active(state.powered);
        let body = &self.popup.body;
        self.popup.clear();
        if state.powered {
            self.add_devices(state);
        } else {
            self.searching.set(None);
            body.append(&centered("Bluetooth is off", &["status"]));
        }

        let footer = hbox(8);
        let (text, class) = &*self.status.borrow();
        footer.append(&wrapped(text, &[class]));
        if state.powered && self.searching.get().is_none() {
            let add = button("Add a device…", &["flat"]);
            add.connect_clicked(glib::clone!(
                #[strong(rename_to = view)]
                self,
                move |_| view.search()
            ));
            footer.append(&add);
        }
        body.append(&footer);
    }

    fn add_devices(self: &Rc<Self>, state: &State) {
        let body = &self.popup.body;
        let (paired, new) = (state.paired(), state.found());
        if !paired.is_empty() {
            body.append(&label("My devices", &["dim"]));
            for device in &paired {
                body.append(&self.device_row(device));
            }
        }
        let searching = self.searching.get().is_some();
        if searching || !new.is_empty() {
            let title = if searching { "New devices  (searching…)" } else { "New devices" };
            body.append(&label(title, &["dim"]));
            for device in &new {
                body.append(&self.device_row(device));
            }
            if new.is_empty() {
                body.append(&centered("Put the device in pairing mode", &["status"]));
            }
        } else if paired.is_empty() {
            body.append(&centered("No devices yet", &["status"]));
        }
    }

    fn device_row(self: &Rc<Self>, device: &Device) -> gtk4::Box {
        let tag = if self.busy.borrow().as_ref() == Some(&device.path) {
            "…".to_owned()
        } else if device.connected {
            let battery = device.battery.map(|percent| format!(" · {percent}%"));
            format!("connected{}", battery.unwrap_or_default())
        } else if device.paired {
            String::new()
        } else {
            "pair".to_owned()
        };
        let content = hbox(10);
        content.append(&label(device.icon, &["icon"]));
        content.append(&elided(&device.name, &[]));
        if !tag.is_empty() {
            content.append(&label(&tag, &["dim"]));
        }
        let main = gtk4::Button::builder()
            .child(&content)
            .css_classes(["network"])
            .hexpand(true)
            .build();
        if device.connected {
            main.add_css_class("current");
        }
        main.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            #[strong]
            device,
            move |_| view.tapped(&device)
        ));
        let row = hbox(6);
        row.append(&main);
        if device.paired {
            let forget = button("󰆴", &["small", "danger", "icon-button"]);
            forget.set_valign(gtk4::Align::Fill);
            forget.connect_clicked(glib::clone!(
                #[strong(rename_to = view)]
                self,
                #[strong]
                device,
                move |_| view.forget(&device)
            ));
            row.append(&forget);
        }
        row
    }

    // ------------------------------------------------------------ actions

    fn switched(self: &Rc<Self>, on: bool) {
        if on == self.powered.replace(on) {
            return; // moved by a refresh, not by the user
        }
        self.switching.set(true);
        self.switch.set_sensitive(false);
        self.say("");
        let view = self.clone();
        glib::spawn_future_local(async move {
            if let Err(err) = set_power(on).await {
                view.say_error(format!("That didn't work: {}", reason(&err)));
            }
            view.switching.set(false);
            view.switch.set_sensitive(true);
            view.refresh();
        });
    }

    fn search(self: &Rc<Self>) {
        let view = self.clone();
        glib::spawn_future_local(async move {
            let Some(adapter) = State::read().await.adapter else {
                return;
            };
            let adapter = object(&adapter, ADAPTER);
            if let Err(err) = adapter.method("StartDiscovery", ().to_variant()).await {
                view.say_error(format!("Couldn't search: {}", reason(&err)));
                view.refresh();
                return;
            }
            let search = view.searches.get() + 1;
            view.searches.set(search);
            view.searching.set(Some(search));
            if view.popup.is_closed() {
                view.stop_search();
                return;
            }
            view.say("");
            view.refresh();
            let popup = view.popup.clone();
            popup.after(SEARCH, move || {
                if view.searching.get() == Some(search) {
                    view.stop_search();
                }
            });
        });
    }

    fn stop_search(self: &Rc<Self>) {
        if self.searching.take().is_none() {
            return;
        }
        let view = self.clone();
        glib::spawn_future_local(async move {
            if let Some(adapter) = State::read().await.adapter {
                let adapter = object(&adapter, ADAPTER);
                let _ = adapter.method("StopDiscovery", ().to_variant()).await;
            }
            view.refresh();
        });
    }

    fn tapped(self: &Rc<Self>, device: &Device) {
        if self.busy.borrow().is_some() {
            return;
        }
        self.busy.replace(Some(device.path.clone()));
        let name = &device.name;
        self.say(match (device.connected, device.paired) {
            (true, _) => format!("Disconnecting {name}…"),
            (_, true) => format!("Connecting {name}…"),
            _ => format!("Pairing with {name}…"),
        });
        if !device.paired {
            self.stop_search(); // searching slows pairing down
        }
        self.refresh();
        let (view, device) = (self.clone(), device.clone());
        glib::spawn_future_local(async move {
            let result = view.toggle(&device).await;
            view.busy.take();
            match result {
                Ok(done) => view.say(format!("{done} {}", device.name)),
                Err(err) => view.say_error(format!("{}: {}", device.name, reason(&err))),
            }
            view.refresh();
        });
    }

    /// Connects or disconnects, pairing first if needed. This goes on if the
    /// pop-up is closed meanwhile.
    async fn toggle(self: &Rc<Self>, device: &Device) -> Result<&'static str, glib::Error> {
        let target = object(&device.path, DEVICE);
        if device.connected {
            target.slow_method("Disconnect", SLOW_MS).await?;
            return Ok("Disconnected");
        }
        if !device.paired {
            pair(&device.path).await?;
            // so it reconnects by itself next time
            let _ = target.set_property("Trusted", true).await;
            self.say(format!("Paired. Connecting {}…", device.name));
            self.refresh();
        }
        target.slow_method("Connect", SLOW_MS).await?;
        Ok("Connected")
    }

    fn forget(self: &Rc<Self>, device: &Device) {
        let (view, device) = (self.clone(), device.clone());
        glib::spawn_future_local(async move {
            let Some(adapter) = State::read().await.adapter else {
                return;
            };
            let path = glib::variant::ObjectPath::try_from(device.path).expect("came from D-Bus");
            let adapter = object(&adapter, ADAPTER);
            match adapter.method("RemoveDevice", (path,).to_variant()).await {
                Ok(_) => view.say(format!("Forgot {}", device.name)),
                Err(err) => view.say_error(format!("Couldn't forget: {}", reason(&err))),
            }
            view.refresh();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_are_sorted_and_signals_ignored() {
        let device = |name: &str, paired, connected, rssi| Device {
            path: name.to_owned(),
            name: name.to_owned(),
            icon: icon(""),
            paired,
            connected,
            battery: None,
            rssi,
        };
        let mut state = State {
            adapter: None,
            powered: true,
            devices: vec![
                device("beta", true, false, None),
                device("Alpha", true, false, None),
                device("zeta", true, true, None),
                device("far", false, false, Some(-90)),
                device("near", false, false, Some(-40)),
                device("gone", false, false, None),
            ],
        };
        let names = |devices: Vec<&Device>| -> Vec<String> {
            devices.iter().map(|d| d.name.clone()).collect()
        };
        assert_eq!(names(state.paired()), ["zeta", "Alpha", "beta"]);
        assert_eq!(names(state.found()), ["near", "far"]);

        let before = state.without_signals();
        state.devices[3].rssi = Some(-80);
        assert_eq!(state.without_signals(), before);
        state.devices[3].rssi = None; // out of range is a change
        assert_ne!(state.without_signals(), before);
    }
}
