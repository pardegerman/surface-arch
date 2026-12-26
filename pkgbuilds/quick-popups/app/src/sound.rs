//! Sound: mute and volume, one button per usable output (speakers,
//! headphones, Bluetooth earbuds), a microphone switch and a link to the full
//! mixer. Uses pactl (PipeWire's PulseAudio interface).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::command::{self, Lines};
use crate::popup::{Popup, Slider, button, centered, hbox, label, latest_only};

// ---------------------------------------------------------------- pactl

#[derive(Deserialize)]
struct Defaults {
    default_sink_name: String,
    default_source_name: String,
}

#[derive(Deserialize)]
struct Device {
    name: String,
    description: Option<String>,
    mute: bool,
    volume: HashMap<String, Volume>,
    #[serde(default)]
    ports: Vec<Port>,
    active_port: Option<String>,
}

#[derive(Deserialize)]
struct Volume {
    value_percent: String,
}

#[derive(Deserialize)]
struct Port {
    name: String,
    #[serde(default)]
    availability: String,
}

#[derive(Deserialize)]
struct Playing {
    index: u32,
}

/// Starts pactl right away; the future gives its parsed output.
fn pactl<T: DeserializeOwned>(args: &[&str]) -> impl Future<Output = Option<T>> + use<T> {
    let output = command::output(&[&["pactl", "-f", "json"], args].concat());
    async move { serde_json::from_str(&output.await).ok() }
}

impl Device {
    /// The channels' average.
    fn percent(&self) -> i32 {
        let values: Vec<i32> = self
            .volume
            .values()
            .filter_map(|v| v.value_percent.trim_end_matches('%').trim().parse().ok())
            .collect();
        match values.len() as i32 {
            0 => 0,
            count => (f64::from(values.iter().sum::<i32>()) / f64::from(count)).round() as i32,
        }
    }

    fn description(&self) -> &str {
        self.description.as_deref().unwrap_or(&self.name)
    }

    /// The outputs of this sink that can be used now: its ports with
    /// something plugged in, or the sink itself.
    fn outputs(&self, default_sink: &str) -> Vec<Output> {
        let output = |text: &str, icon, port: Option<&Port>| Output {
            text: text.to_owned(),
            icon,
            sink: self.name.clone(),
            port: port.map(|port| port.name.clone()),
            current: self.name == default_sink
                && port.is_none_or(|port| self.active_port.as_ref() == Some(&port.name)),
        };
        if self.name.starts_with("bluez_output") {
            return vec![output(self.description(), "󰂯", None)];
        }
        let name = if self.description().contains("Built-in") {
            "Speakers"
        } else {
            self.description()
        };
        let usable = self.ports.iter().filter(|port| port.availability != "not available");
        let ports: Vec<_> = usable
            .map(|port| {
                if port.name.to_lowercase().contains("headphone") {
                    output("Headphones", "󰋋", Some(port))
                } else {
                    output(name, "󰓃", Some(port))
                }
            })
            .collect();
        if ports.is_empty() { vec![output(name, "󰓃", None)] } else { ports }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Output {
    text: String,
    icon: &'static str,
    sink: String,
    port: Option<String>,
    current: bool,
}

/// What the widgets are built for; the volume only moves the slider.
#[derive(Clone, PartialEq)]
struct Layout {
    sink: String,
    muted: bool,
    outputs: Vec<Output>,
    /// None without a microphone
    microphone_on: Option<bool>,
}

/// The default output's volume and all else to show; None without an output.
async fn read() -> Option<(i32, Layout)> {
    // all three run at the same time
    let defaults = pactl::<Defaults>(&["info"]);
    let sinks = pactl::<Vec<Device>>(&["list", "sinks"]);
    let sources = pactl::<Vec<Device>>(&["list", "sources"]);
    let (defaults, sinks, sources) = (defaults.await?, sinks.await?, sources.await);

    let sink = sinks.iter().find(|sink| sink.name == defaults.default_sink_name)?;
    let source = sources
        .iter()
        .flatten()
        .find(|source| source.name == defaults.default_source_name);
    let layout = Layout {
        sink: sink.name.clone(),
        muted: sink.mute,
        outputs: sinks.iter().flat_map(|s| s.outputs(&sink.name)).collect(),
        microphone_on: source.map(|source| !source.mute),
    };
    Some((sink.percent(), layout))
}

// ---------------------------------------------------------------- the pop-up

struct View {
    popup: Rc<Popup>,
    /// What is on screen, with the slider and its percentage.
    shown: RefCell<Option<(Layout, Slider, gtk4::Label)>>,
    /// An update is on its way: one per burst of events.
    pending: Cell<bool>,
}

pub fn open() -> Rc<Popup> {
    let popup = Popup::new("Sound");
    let view = Rc::new(View {
        popup: popup.clone(),
        shown: RefCell::default(),
        pending: Cell::new(false),
    });
    view.update();
    view.follow_events();
    popup
}

impl View {
    /// Follows changes made elsewhere: volume keys, earbuds connecting.
    fn follow_events(self: &Rc<Self>) {
        let Some(events) = Lines::of(&["pactl", "subscribe"]) else {
            return;
        };
        let events = Rc::new(events);
        let weak = Rc::downgrade(self);
        let reader = glib::spawn_future_local(async move {
            while let Some(line) = events.next().await {
                let Some(view) = weak.upgrade() else { break };
                let relevant = ["sink", "source", "server"].iter().any(|what| line.contains(what));
                if relevant && !view.pending.replace(true) {
                    let popup = view.popup.clone();
                    popup.after(Duration::from_millis(100), move || {
                        view.pending.set(false);
                        view.update();
                    });
                }
            }
        });
        // drops the reader, which stops pactl
        self.popup.connect_closed(move || reader.abort());
    }

    fn update(self: &Rc<Self>) {
        let view = self.clone();
        let refresh = self.popup.start_refresh();
        glib::spawn_future_local(async move {
            let state = read().await;
            if view.popup.is_current(refresh) {
                view.show(state);
                view.popup.present();
            }
        });
    }

    fn show(self: &Rc<Self>, state: Option<(i32, Layout)>) {
        let Some((percent, layout)) = state else {
            self.shown.take();
            self.popup.clear();
            self.popup.body.append(&centered("No sound output found", &["status"]));
            return;
        };
        if let Some((shown, slider, text)) = &*self.shown.borrow()
            && *shown == layout
        {
            if slider.follow(percent.min(100)) {
                text.set_text(&format!("{percent}%"));
            }
            return;
        }
        self.popup.clear();
        let (slider, text) = self.add_volume(percent, layout.muted);
        self.add_outputs(&layout.outputs);
        if let Some(on) = layout.microphone_on {
            self.add_microphone(on);
        }
        let more = button("Sound settings…", &["flat"]);
        more.set_halign(gtk4::Align::End);
        more.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |_| {
                command::launch(&["pavucontrol"]);
                view.popup.close();
            }
        ));
        self.popup.body.append(&more);
        self.shown.replace(Some((layout, slider, text)));
    }

    fn add_volume(self: &Rc<Self>, percent: i32, muted: bool) -> (Slider, gtk4::Label) {
        let mute = gtk4::Button::new();
        mute.set_child(Some(&centered(if muted { "󰝟" } else { "󰕾" }, &["icon"])));
        mute.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |_| view.run_then_update(vec!["set-sink-mute", "@DEFAULT_SINK@", "toggle"])
        ));

        let text = label(&format!("{percent}%"), &[]);
        text.set_width_chars(4);
        let send = latest_only(async |value| {
            let volume = format!("{value}%");
            command::run(&["pactl", "set-sink-volume", "@DEFAULT_SINK@", &volume]).await;
        });
        let slider = Slider::new(
            0,
            100,
            percent.min(100),
            glib::clone!(
                #[strong]
                text,
                move |value| {
                    text.set_text(&format!("{value}%"));
                    send(value);
                }
            ),
        );
        if muted {
            mute.add_css_class("muted");
            slider.scale.add_css_class("muted");
        }
        let row = hbox(10);
        row.append(&mute);
        row.append(&slider.scale);
        row.append(&text);
        self.popup.body.append(&row);
        (slider, text)
    }

    fn add_outputs(self: &Rc<Self>, outputs: &[Output]) {
        if outputs.len() > 1 {
            self.popup.body.append(&label("Output", &["dim"]));
        }
        let buttons = gtk4::FlowBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .column_spacing(8)
            .row_spacing(8)
            .max_children_per_line(3)
            .build();
        for output in outputs {
            let content = hbox(8);
            content.append(&label(output.icon, &["icon"]));
            content.append(&label(&output.text, &[]));
            let button = gtk4::Button::builder().child(&content).build();
            if output.current {
                button.add_css_class("current");
            }
            button.connect_clicked(glib::clone!(
                #[strong(rename_to = view)]
                self,
                #[strong]
                output,
                move |_| {
                    let (view, output) = (view.clone(), output.clone());
                    glib::spawn_future_local(async move {
                        choose(&output).await;
                        view.update();
                    });
                }
            ));
            buttons.append(&button);
        }
        self.popup.body.append(&buttons);
    }

    fn add_microphone(self: &Rc<Self>, on: bool) {
        let switch = gtk4::Switch::builder()
            .active(on)
            .valign(gtk4::Align::Center)
            .build();
        switch.connect_active_notify(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |switch| {
                let on = switch.is_active();
                // already on screen: the event that follows needs no rebuild
                if let Some((layout, ..)) = &mut *view.shown.borrow_mut() {
                    layout.microphone_on = Some(on);
                }
                let mute = if on { "0" } else { "1" };
                view.run_then_update(vec!["set-source-mute", "@DEFAULT_SOURCE@", mute]);
            }
        ));
        let text = label("Microphone", &[]);
        text.set_hexpand(true);
        let row = hbox(10);
        row.append(&label("󰍬", &["icon"]));
        row.append(&text);
        row.append(&switch);
        self.popup.body.append(&row);
    }

    fn run_then_update(self: &Rc<Self>, args: Vec<&'static str>) {
        let view = self.clone();
        glib::spawn_future_local(async move {
            command::run(&[&["pactl"], &args[..]].concat()).await;
            view.update();
        });
    }
}

/// Makes an output the default, and moves what's playing to it.
async fn choose(output: &Output) {
    command::run(&["pactl", "set-default-sink", &output.sink]).await;
    if let Some(port) = &output.port {
        command::run(&["pactl", "set-sink-port", &output.sink, port]).await;
    }
    let playing = pactl::<Vec<Playing>>(&["list", "sink-inputs"]).await;
    for stream in playing.unwrap_or_default() {
        let index = stream.index.to_string();
        command::run(&["pactl", "move-sink-input", &index, &output.sink]).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(json: &str) -> Device {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn built_in_sound_card() {
        let sink = device(
            r#"{"name": "alsa", "description": "Built-in Audio", "mute": false,
                "volume": {"front-left": {"value_percent": "60%"},
                           "front-right": {"value_percent": "65%"}},
                "ports": [{"name": "analog-output-speaker", "availability": "availability unknown"},
                          {"name": "analog-output-headphones", "availability": "available"},
                          {"name": "hdmi", "availability": "not available"}],
                "active_port": "analog-output-headphones"}"#,
        );
        assert_eq!(sink.percent(), 63);
        let outputs = sink.outputs("alsa");
        let texts: Vec<_> = outputs.iter().map(|o| (o.text.as_str(), o.current)).collect();
        assert_eq!(texts, [("Speakers", false), ("Headphones", true)]);
        assert!(sink.outputs("other").iter().all(|o| !o.current));
    }

    #[test]
    fn earbuds_without_ports() {
        let sink = device(
            r#"{"name": "bluez_output.1", "description": "Buds", "mute": true, "volume": {},
                "ports": [{"name": "headset-output"}], "active_port": null}"#,
        );
        assert_eq!(sink.percent(), 0);
        let outputs = sink.outputs("bluez_output.1");
        assert_eq!(outputs.len(), 1);
        assert_eq!((outputs[0].text.as_str(), outputs[0].current), ("Buds", true));
        assert_eq!(outputs[0].port, None);
    }
}
