//! Battery: charge and time left (UPower), a screen brightness slider
//! (sysfs, set through logind) and the power mode (power-profiles-daemon).

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;

use crate::dbus::Object;
use crate::popup::{Popup, Slider, label, latest_only};

/// Percent: never all the way to a black screen.
const MIN_BRIGHTNESS: i32 = 5;

static BATTERY: Object = Object {
    service: "org.freedesktop.UPower",
    path: Cow::Borrowed("/org/freedesktop/UPower/devices/DisplayDevice"),
    interface: "org.freedesktop.UPower.Device",
};
static POWER_PROFILES: Object = Object {
    service: "org.freedesktop.UPower.PowerProfiles",
    path: Cow::Borrowed("/org/freedesktop/UPower/PowerProfiles"),
    interface: "org.freedesktop.UPower.PowerProfiles",
};
/// logind lets the logged-in user set the backlight of their session.
static SESSION: Object = Object {
    service: "org.freedesktop.login1",
    path: Cow::Borrowed("/org/freedesktop/login1/session/auto"),
    interface: "org.freedesktop.login1.Session",
};

const PROFILES: [(&str, &str, &str); 3] = [
    ("power-saver", "󰌪", "Saver"),
    ("balanced", "󰾅", "Balanced"),
    ("performance", "󰓅", "Fast"),
];

pub fn open() -> Rc<Popup> {
    let popup = Popup::new("Battery");
    add_battery(&popup);
    if let Some(backlight) = Backlight::find() {
        add_brightness(&popup, backlight);
    }
    add_profiles(&popup);
    popup.present();
    popup
}

// ---------------------------------------------------------------- charge

#[derive(Debug, Clone, Copy, PartialEq)]
struct Battery {
    percentage: f64,
    state: u32,
    seconds_to_empty: i64,
    seconds_to_full: i64,
    watts: f64,
}

const CHARGING: u32 = 1;
const DISCHARGING: u32 = 2;
const PENDING_DISCHARGE: u32 = 6;

impl Battery {
    async fn read() -> Option<Self> {
        let properties = BATTERY.properties().await.ok()?;
        Some(Self {
            percentage: properties.get("Percentage")?,
            state: properties.get("State")?,
            seconds_to_empty: properties.get("TimeToEmpty")?,
            seconds_to_full: properties.get("TimeToFull")?,
            watts: properties.get("EnergyRate")?,
        })
    }

    fn icon(&self) -> &'static str {
        if self.state == CHARGING {
            return "󰂄";
        }
        ["󰁺", "󰁼", "󰁾", "󰂀", "󰂂", "󰁹"][((self.percentage / 20.0) as usize).min(5)]
    }

    fn state_text(&self) -> &'static str {
        match self.state {
            CHARGING => "Charging",
            DISCHARGING | PENDING_DISCHARGE => "On battery",
            3 => "Empty",
            4 => "Full",
            5 => "Plugged in, not charging",
            _ => "Battery",
        }
    }

    /// Time left or to full, and the power draw, as far as they are known.
    fn detail(&self) -> String {
        let discharging = matches!(self.state, DISCHARGING | PENDING_DISCHARGE);
        let mut parts = Vec::new();
        if self.state == CHARGING && self.seconds_to_full > 0 {
            parts.push(format!("Full in {}", duration(self.seconds_to_full)));
        } else if discharging && self.seconds_to_empty > 0 {
            parts.push(format!("{} left", duration(self.seconds_to_empty)));
        }
        if (self.state == CHARGING || discharging) && self.watts != 0.0 {
            parts.push(format!("{:.1} W", self.watts));
        }
        parts.join("  ·  ")
    }
}

fn duration(seconds: i64) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn add_battery(popup: &Popup) {
    let charge = label("", &[]);
    popup.titlebar.append(&charge);

    let icon = label("", &["icon"]);
    icon.set_xalign(0.5);
    icon.set_width_chars(2);
    let state = label("", &[]);
    let detail = label("", &["dim"]);
    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    text.append(&state);
    text.append(&detail);
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    row.append(&icon);
    row.append(&text);
    popup.body.append(&row);

    let update = move || {
        let (charge, icon, state, detail) =
            (charge.clone(), icon.clone(), state.clone(), detail.clone());
        glib::spawn_future_local(async move {
            let Some(battery) = Battery::read().await else {
                state.set_text("No battery information");
                return;
            };
            charge.set_text(&format!("{:.0}%", battery.percentage));
            icon.set_text(battery.icon());
            state.set_text(battery.state_text());
            detail.set_text(&battery.detail());
        });
    };
    update();
    popup.every(Duration::from_secs(10), update);
}

// ---------------------------------------------------------------- brightness

struct Backlight {
    name: String,
    dir: PathBuf,
    max: i32,
}

fn read_number(path: &Path) -> Option<i32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

impl Backlight {
    fn find() -> Option<Self> {
        let mut dirs: Vec<_> = std::fs::read_dir("/sys/class/backlight")
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        dirs.sort();
        let dir = dirs.into_iter().next()?;
        Some(Self {
            name: dir.file_name()?.to_str()?.to_owned(),
            max: read_number(&dir.join("max_brightness")).filter(|&max| max > 0)?,
            dir,
        })
    }

    fn percent(&self) -> Option<i32> {
        read_number(&self.dir.join("brightness")).map(|raw| to_percent(raw, self.max))
    }

    async fn set_percent(&self, percent: i32) -> Result<(), glib::Error> {
        let raw = from_percent(percent, self.max);
        let args = ("backlight", self.name.as_str(), raw).to_variant();
        SESSION.method("SetBrightness", args).await.map(drop)
    }
}

fn to_percent(raw: i32, max: i32) -> i32 {
    (f64::from(raw) * 100.0 / f64::from(max)).round() as i32
}

fn from_percent(percent: i32, max: i32) -> u32 {
    (f64::from(percent) * f64::from(max) / 100.0).round() as u32
}

fn add_brightness(popup: &Popup, backlight: Backlight) {
    let Some(now) = backlight.percent() else {
        return;
    };
    let backlight = Rc::new(backlight);
    let percent = label(&format!("{now}%"), &[]);
    percent.set_width_chars(4);

    let send = latest_only(glib::clone!(
        #[strong]
        backlight,
        async move |value| {
            if let Err(err) = backlight.set_percent(value).await {
                eprintln!("can't set the brightness: {err}");
            }
        }
    ));
    let slider = Slider::new(
        MIN_BRIGHTNESS,
        100,
        now.max(MIN_BRIGHTNESS),
        glib::clone!(
            #[strong]
            percent,
            move |value| {
                percent.set_text(&format!("{value}%"));
                send(value);
            }
        ),
    );

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    row.append(&label("󰃠", &["icon"]));
    row.append(&slider.scale);
    row.append(&percent);
    popup.body.append(&label("Screen brightness", &["dim"]));
    popup.body.append(&row);

    // follow the brightness keys; sysfs is cheap enough to poll
    popup.every(Duration::from_millis(300), move || {
        if let Some(now) = backlight.percent()
            && slider.follow(now.max(MIN_BRIGHTNESS))
        {
            percent.set_text(&format!("{now}%"));
        }
    });
}

// ---------------------------------------------------------------- power mode

fn add_profiles(popup: &Popup) {
    let row = gtk4::Box::builder().spacing(8).homogeneous(true).build();
    let mut buttons = Vec::new();
    for (profile, icon, text) in PROFILES {
        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        for line in [label(icon, &["icon"]), label(text, &[])] {
            line.set_xalign(0.5);
            content.append(&line);
        }
        let button = gtk4::Button::builder().child(&content).build();
        row.append(&button);
        buttons.push((profile, button));
    }

    // no daemon, no buttons
    let section = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .build();
    section.append(&label("Power mode", &["dim"]));
    section.append(&row);
    popup.body.append(&section);

    for (profile, button) in &buttons {
        let profile = *profile;
        let targets: Vec<_> = buttons.iter().map(|(p, b)| (*p, b.downgrade())).collect();
        let section = section.downgrade();
        button.connect_clicked(move |_| {
            let (targets, section) = (targets.clone(), section.clone());
            glib::spawn_future_local(async move {
                if let Err(err) = POWER_PROFILES.set_property("ActiveProfile", profile).await {
                    eprintln!("can't set the power mode: {err}");
                }
                show_profile(&targets, &section).await;
            });
        });
    }
    let targets: Vec<_> = buttons.iter().map(|(p, b)| (*p, b.downgrade())).collect();
    let section = section.downgrade();
    glib::spawn_future_local(async move { show_profile(&targets, &section).await });
}

/// Highlights the active profile's button.
async fn show_profile(
    buttons: &[(&str, glib::WeakRef<gtk4::Button>)],
    section: &glib::WeakRef<gtk4::Box>,
) {
    let active: Option<String> = match POWER_PROFILES.properties().await {
        Ok(properties) => properties.get("ActiveProfile"),
        Err(_) => None,
    };
    if let Some(section) = section.upgrade() {
        section.set_visible(active.is_some());
    }
    for (profile, button) in buttons {
        let Some(button) = button.upgrade() else {
            continue;
        };
        if active.as_deref() == Some(*profile) {
            button.add_css_class("current");
        } else {
            button.remove_css_class("current");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(state: u32) -> Battery {
        Battery {
            percentage: 80.0,
            state,
            seconds_to_empty: 7260,
            seconds_to_full: 1800,
            watts: 6.25,
        }
    }

    #[test]
    fn durations_round_to_minutes() {
        assert_eq!(duration(29), "0 min");
        assert_eq!(duration(3570), "1 h 0 min");
        assert_eq!(duration(7260), "2 h 1 min");
    }

    #[test]
    fn detail_shows_what_is_known() {
        assert_eq!(battery(DISCHARGING).detail(), "2 h 1 min left  ·  6.2 W");
        assert_eq!(battery(CHARGING).detail(), "Full in 30 min  ·  6.2 W");
        assert_eq!(battery(4).detail(), "");
        let unknown = Battery { seconds_to_empty: 0, ..battery(DISCHARGING) };
        assert_eq!(unknown.detail(), "6.2 W");
    }

    #[test]
    fn icons_cover_the_range() {
        for (percentage, icon) in [(0.0, "󰁺"), (19.9, "󰁺"), (99.0, "󰂂"), (100.0, "󰁹")] {
            assert_eq!(Battery { percentage, ..battery(DISCHARGING) }.icon(), icon);
        }
    }

    #[test]
    fn brightness_survives_a_round_trip() {
        for max in [100, 937, 7500] {
            for percent in MIN_BRIGHTNESS..=100 {
                assert_eq!(to_percent(from_percent(percent, max) as i32, max), percent);
            }
        }
    }
}
