//! iwd over D-Bus: networks, connecting with a password agent, saved
//! networks, the captive-portal check and the cleanup of unused networks.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::gio;
use gtk4::glib::{self, DateTime};
use gtk4::prelude::*;

use crate::command;
use crate::dbus::{Object, managed_objects, reason, system_bus};

const SERVICE: &str = "net.connman.iwd";
const DEVICE: &str = "net.connman.iwd.Device";
const STATION: &str = "net.connman.iwd.Station";
const NETWORK: &str = "net.connman.iwd.Network";
const KNOWN_NETWORK: &str = "net.connman.iwd.KnownNetwork";

pub const FORGET_DAYS: i64 = 30;

fn object(path: &str, interface: &'static str) -> Object {
    Object { service: SERVICE, path: path.to_owned().into(), interface }
}

// ---------------------------------------------------------------- state

#[derive(Debug, Clone)]
pub struct Network {
    pub path: String,
    pub name: String,
    /// "open", "psk", "8021x", ...
    pub security: String,
    /// dBm * 100
    pub signal: i16,
    /// The saved network's path
    pub known: Option<String>,
    pub connected: bool,
}

#[derive(Debug, Clone)]
pub struct KnownNetwork {
    pub path: String,
    pub name: String,
    pub auto_connect: bool,
    pub last_connected: Option<DateTime>,
}

/// Everything at one moment.
#[derive(Default)]
pub struct State {
    device: Option<String>,
    station: Option<String>,
    pub powered: bool,
    pub scanning: bool,
    /// In range: the connected one first, then the strongest.
    pub networks: Vec<Network>,
    /// Saved: the most recently used first.
    pub known: Vec<KnownNetwork>,
}

impl State {
    pub async fn read() -> Result<Self, glib::Error> {
        let mut state = Self::default();
        let mut connected = None;
        for (path, interfaces) in managed_objects(SERVICE, "/").await? {
            if let Some(device) = interfaces.get(DEVICE) {
                state.powered = device.get("Powered").unwrap_or(false);
                state.device = Some(path.clone());
            }
            if let Some(station) = interfaces.get(STATION) {
                state.scanning = station.get("Scanning").unwrap_or(false);
                if station.get::<String>("State").as_deref() == Some("connected") {
                    connected = station.get::<String>("ConnectedNetwork");
                }
                state.station = Some(path.clone());
            }
            if let Some(network) = interfaces.get(NETWORK) {
                state.networks.push(Network {
                    name: network.get("Name").unwrap_or_default(),
                    security: network.get("Type").unwrap_or_default(),
                    signal: i16::MIN,
                    known: network.get("KnownNetwork").filter(|known: &String| known != "/"),
                    connected: false,
                    path: path.clone(),
                });
            }
            if let Some(known) = interfaces.get(KNOWN_NETWORK) {
                state.known.push(KnownNetwork {
                    name: known.get("Name").unwrap_or_default(),
                    auto_connect: known.get("AutoConnect").unwrap_or(false),
                    last_connected: known
                        .get::<String>("LastConnectedTime")
                        .and_then(|time| DateTime::from_iso8601(&time, None).ok()),
                    path,
                });
            }
        }
        state.known.sort_by(|a, b| b.last_connected.cmp(&a.last_connected));
        state.add_signals(connected.as_deref()).await;
        Ok(state)
    }

    /// Fills in the signals, and drops networks no longer in range.
    async fn add_signals(&mut self, connected: Option<&str>) {
        let mut in_range = Vec::new();
        if let Some(station) = &self.station
            && let Ok(reply) = object(station, STATION)
                .method("GetOrderedNetworks", ().to_variant())
                .await
        {
            for entry in reply.child_value(0).iter() {
                let path: Option<String> = entry.child_value(0).get();
                in_range.push((path, entry.child_value(1).get().unwrap_or(i16::MIN)));
            }
        }
        self.networks.retain_mut(|network| {
            let found = in_range
                .iter()
                .find(|(path, _)| path.as_ref() == Some(&network.path));
            if let Some((_, signal)) = found {
                network.signal = *signal;
                network.connected = connected == Some(&network.path);
            }
            found.is_some()
        });
        self.networks.sort_by_key(|n| (!n.connected, std::cmp::Reverse(n.signal)));
    }

    pub async fn set_powered(&self, on: bool) -> Result<(), glib::Error> {
        match &self.device {
            Some(device) => object(device, DEVICE).set_property("Powered", on).await,
            None => Ok(()),
        }
    }

    /// Fails harmlessly if a scan is running already, or Wi-Fi is off.
    pub async fn scan(&self) {
        if let Some(station) = &self.station {
            let _ = object(station, STATION).method("Scan", ().to_variant()).await;
        }
    }

    pub async fn disconnect(&self) -> Result<(), glib::Error> {
        match &self.station {
            Some(station) => {
                let station = object(station, STATION);
                station.method("Disconnect", ().to_variant()).await.map(drop)
            }
            None => Ok(()),
        }
    }
}

pub async fn set_auto_connect(known: &str, on: bool) -> Result<(), glib::Error> {
    object(known, KNOWN_NETWORK).set_property("AutoConnect", on).await
}

pub async fn forget(known: &str) -> Result<(), glib::Error> {
    let known = object(known, KNOWN_NETWORK);
    known.method("Forget", ().to_variant()).await.map(drop)
}

// ---------------------------------------------------------------- connecting

const AGENT_PATH: &str = "/surfacearch/wifi/agent";
const AGENT_XML: &str = r#"<node><interface name="net.connman.iwd.Agent">
  <method name="Release"/>
  <method name="RequestPassphrase"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
  <method name="RequestPrivateKeyPassphrase"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
  <method name="RequestUserNameAndPassword"><arg type="o" direction="in"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
  <method name="RequestUserPassword"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
  <method name="Cancel"><arg type="s" direction="in"/></method>
</interface></node>"#;

pub enum ConnectError {
    /// iwd asked for the password and then failed.
    Password,
    Other(String),
}

/// Connects; iwd asks our agent for the password. It is given only once:
/// being asked again means it was wrong.
pub async fn connect(network: &str, password: Option<String>) -> Result<(), ConnectError> {
    let other = |err: glib::Error| ConnectError::Other(reason(&err));
    let bus = system_bus().await.map_err(other)?;
    let interface = gio::DBusNodeInfo::for_xml(AGENT_XML)
        .ok()
        .and_then(|node| node.lookup_interface("net.connman.iwd.Agent"))
        .expect("the agent's XML is valid");
    let asked = Rc::new(Cell::new(false));
    let had_password = password.is_some();
    let agent = bus
        .register_object(AGENT_PATH, &interface)
        .method_call(glib::clone!(
            #[strong]
            asked,
            move |_, _, _, _, method, _, invocation| match (method, &password) {
                ("RequestPassphrase", Some(password)) if !asked.replace(true) => {
                    invocation.return_value(Some(&(password,).to_variant()));
                }
                ("Release" | "Cancel", _) => invocation.return_value(None),
                _ => invocation
                    .return_dbus_error("net.connman.iwd.Agent.Error.Canceled", "Cancelled"),
            }
        ))
        .build()
        .map_err(other)?;

    let manager = object("/net/connman/iwd", "net.connman.iwd.AgentManager");
    let path = glib::variant::ObjectPath::try_from(AGENT_PATH.to_owned()).expect("a valid path");
    let args = (path,).to_variant();
    let _ = manager.method("RegisterAgent", args.clone()).await;
    let result = object(network, NETWORK).slow_method("Connect", 60_000).await;
    let _ = manager.method("UnregisterAgent", args).await;
    let _ = bus.unregister_object(agent);

    result.map_err(|err| {
        if had_password && asked.get() { ConnectError::Password } else { other(err) }
    })
}

// ---------------------------------------------------------------- captive portals

const PROBE_URL: &str = "http://detectportal.firefox.com/success.txt";
const PORTAL_FALLBACK: &str = "http://neverssl.com/";

#[derive(Debug, PartialEq)]
enum Internet {
    Online,
    /// A login page is in the way.
    Portal(String),
    NoAnswer,
}

async fn probe() -> Internet {
    let format = "\n%{http_code} %{redirect_url}";
    let curl = ["curl", "--silent", "--max-time", "5", "--write-out", format, PROBE_URL];
    judge(&command::output(&curl).await)
}

/// `output`: the page, then a line with the status and where it redirects to.
fn judge(output: &str) -> Internet {
    let Some((page, result)) = output.rsplit_once('\n') else {
        return Internet::NoAnswer;
    };
    let (status, redirect) = result.split_once(' ').unwrap_or((result, ""));
    match status {
        "" | "000" => Internet::NoAnswer,
        "200" if page.trim() == "success" => Internet::Online,
        // the address comes from the network: only ever open it as a web page
        _ if redirect.starts_with("http://") || redirect.starts_with("https://") => {
            Internet::Portal(redirect.to_owned())
        }
        _ => Internet::Portal(PORTAL_FALLBACK.to_owned()),
    }
}

fn open_page(url: &str) {
    command::launch(&["firefox", "--new-window", url]);
}

pub fn open_portal() {
    open_page(PORTAL_FALLBACK);
}

fn notify(title: &str, body: &str) {
    command::spawn(&["notify-send", "-a", "Wi-Fi", "--", title, body]);
}

/// After connecting: waits for internet, and opens a login page if needed.
pub async fn check_internet(name: &str) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(25) {
        match probe().await {
            Internet::Online => {
                notify(&format!("Connected to {name}"), "Internet works.");
                return;
            }
            Internet::Portal(url) => {
                let title = format!("{name} needs you to sign in");
                notify(&title, "Opening the network's login page.");
                open_page(&url);
                return;
            }
            Internet::NoAnswer => glib::timeout_future_seconds(2).await,
        }
    }
    notify(
        &format!("Connected to {name}"),
        "But no internet yet. If there's a login page, tap the Wi-Fi icon → Sign-in page.",
    );
}

// ---------------------------------------------------------------- keep and cleanup

/// Saved networks marked "Keep" (home, office, hotspot), which the cleanup
/// never forgets: one name per line. Not in the repo.
fn keep_file() -> PathBuf {
    glib::user_config_dir().join("wifi-menu/keep")
}

pub fn kept() -> std::io::Result<BTreeSet<String>> {
    match std::fs::read_to_string(keep_file()) {
        Ok(names) => Ok(names
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(err) => Err(err),
    }
}

pub fn set_kept(name: &str, keep: bool) -> std::io::Result<()> {
    let mut names = kept()?;
    if keep {
        names.insert(name.to_owned());
    } else {
        names.remove(name.trim());
    }
    let file = keep_file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lines: String = names.iter().map(|name| format!("{name}\n")).collect();
    std::fs::write(file, lines)
}

fn days_since(time: &DateTime, now: &DateTime) -> i64 {
    now.difference(time).as_days()
}

pub fn ago(time: Option<&DateTime>) -> String {
    let (Some(time), Ok(now)) = (time, DateTime::now_utc()) else {
        return "never".to_owned();
    };
    match days_since(time, &now) {
        ..1 => "today".to_owned(),
        1 => "yesterday".to_owned(),
        days => format!("{days} days ago"),
    }
}

/// Whether the cleanup may forget a network.
fn is_stale(known: &KnownNetwork, kept: &BTreeSet<String>, now: &DateTime) -> bool {
    !kept.contains(known.name.trim())
        && known
            .last_connected
            .as_ref()
            .is_some_and(|time| days_since(time, now) >= FORGET_DAYS)
}

/// Forgets networks unused for FORGET_DAYS, except kept and connected ones.
pub async fn cleanup() -> Result<(), Box<dyn std::error::Error>> {
    let state = State::read().await?;
    let kept = kept()?; // unreadable: stop, rather than forget kept networks
    let now = DateTime::now_utc()?;
    let mut gone = Vec::new();
    for known in &state.known {
        let connected = state
            .networks
            .iter()
            .any(|network| network.connected && network.name == known.name);
        if !connected && is_stale(known, &kept, &now) {
            forget(&known.path).await?;
            gone.push(known.name.as_str());
        }
    }
    if !gone.is_empty() {
        let title = format!(
            "Forgot {} Wi-Fi network(s) unused for {FORGET_DAYS} days",
            gone.len()
        );
        command::run(&["notify-send", "-a", "Wi-Fi", "--", &title, &gone.join(", ")]).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_answers() {
        let portal = |url: &str| Internet::Portal(url.to_owned());
        assert_eq!(judge("success\n\n200 "), Internet::Online);
        assert_eq!(judge("\n000 "), Internet::NoAnswer);
        assert_eq!(judge(""), Internet::NoAnswer);
        assert_eq!(judge("<html>\nlog in\n200 "), portal(PORTAL_FALLBACK));
        assert_eq!(judge("\n302 https://hotel.example/in"), portal("https://hotel.example/in"));
        assert_eq!(judge("\n302 file:///etc/passwd"), portal(PORTAL_FALLBACK));
    }

    #[test]
    fn cleanup_spares_kept_recent_and_never_used() {
        let now = DateTime::from_utc(2026, 12, 26, 12, 0, 0.0).unwrap();
        let network = |name: &str, days: Option<i32>| KnownNetwork {
            path: String::new(),
            name: name.to_owned(),
            auto_connect: true,
            last_connected: days.map(|days| now.add_days(-days).unwrap()),
        };
        let kept = BTreeSet::from(["Home".to_owned()]);
        assert!(is_stale(&network("Hotel", Some(31)), &kept, &now));
        assert!(!is_stale(&network("Hotel", Some(29)), &kept, &now));
        assert!(!is_stale(&network("Hotel", None), &kept, &now));
        assert!(!is_stale(&network("Home", Some(300)), &kept, &now));
    }
}
