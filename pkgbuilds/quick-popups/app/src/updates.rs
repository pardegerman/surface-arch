//! Updates: what updates.sh last found. What needs care comes first, then a
//! pending restart for a new kernel, then the updates (those the
//! system-update skill watches are marked).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use serde::Deserialize;

use crate::command;
use crate::popup::{Popup, button, centered, elided, even_row, hbox, label, scroll_if, vbox, wrapped};

const CONFIRM: Duration = Duration::from_secs(3);
const MAX_ROWS: usize = 6;

/// updates-data.json, written by updates.sh.
#[derive(Deserialize)]
struct Report {
    checked: i64,
    #[serde(default)]
    updates: Vec<Update>,
    #[serde(default)]
    attention: Vec<String>,
    reboot: Option<Kernel>,
}

#[derive(Deserialize)]
struct Update {
    name: String,
    old: String,
    new: String,
    #[serde(default)]
    aur: bool,
    /// "care", "watched" or empty
    #[serde(default)]
    mark: String,
}

#[derive(Deserialize)]
struct Kernel {
    installed: String,
    running: String,
}

impl Report {
    fn read() -> Option<Self> {
        let path = glib::user_cache_dir().join("updates-data.json");
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }
}

fn ago(checked: i64, now: i64) -> String {
    match (now - checked) / 60 {
        ..1 => "just now".to_owned(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes @ 60..1440 => format!("{} h ago", minutes / 60),
        _ => glib::DateTime::from_unix_local(checked)
            .and_then(|time| time.format("%-d %b %H:%M"))
            .map_or_else(|_| "long ago".to_owned(), Into::into),
    }
}

fn home(path: &str) -> String {
    let path: PathBuf = glib::home_dir().join(path);
    path.to_string_lossy().into_owned()
}

fn script(name: &str) -> String {
    home(&format!(".config/hypr/scripts/{name}"))
}

struct View {
    popup: Rc<Popup>,
    count: gtk4::Label,
    checking: Cell<bool>,
}

pub fn open() -> Rc<Popup> {
    let popup = Popup::new("Updates");
    let view = Rc::new(View {
        popup: popup.clone(),
        count: label("", &[]),
        checking: Cell::new(false),
    });
    popup.titlebar.append(&view.count);
    view.refresh();
    popup.present();
    popup
}

impl View {
    fn refresh(self: &Rc<Self>) {
        let body = &self.popup.body;
        self.popup.clear();
        self.count.set_text("");
        let report = Report::read();
        match &report {
            None => body.append(&centered("Not checked yet", &["status"])),
            Some(report) => {
                if !report.attention.is_empty() {
                    body.append(&attention(&report.attention));
                }
                if let Some(kernel) = &report.reboot {
                    body.append(&self.restart_row(kernel));
                }
                if !report.updates.is_empty() {
                    self.count.set_text(&report.updates.len().to_string());
                    self.add_updates(&report.updates);
                } else if report.reboot.is_none() {
                    body.append(&centered("Everything is up to date", &["status"]));
                }
            }
        }
        body.append(&self.footer(report.as_ref()));
    }

    fn restart_row(self: &Rc<Self>, kernel: &Kernel) -> gtk4::Box {
        let text = vbox(2);
        text.set_hexpand(true);
        text.append(&label("Restart to use the new kernel", &[]));
        let Kernel { installed, running } = kernel;
        text.append(&wrapped(&format!("{installed} installed, {running} running"), &["dim"]));

        let restart = button("Restart", &["small"]);
        restart.set_can_focus(false);
        let armed = Rc::new(Cell::new(false));
        restart.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |button| {
                if armed.get() {
                    view.popup.close();
                    glib::timeout_add_local_once(Duration::from_millis(150), || {
                        command::spawn(&["systemctl", "reboot"]);
                    });
                    return;
                }
                armed.set(true);
                button.add_css_class("confirm");
                button.set_label("Tap again");
                let (button, armed) = (button.clone(), armed.clone());
                view.popup.after(CONFIRM, move || {
                    armed.set(false);
                    button.remove_css_class("confirm");
                    button.set_label("Restart");
                });
            }
        ));

        let row = hbox(10);
        row.append(&label("󰜉", &["icon"]));
        row.append(&text);
        row.append(&restart);
        row
    }

    fn add_updates(self: &Rc<Self>, updates: &[Update]) {
        let body = &self.popup.body;
        let list = vbox(4);
        for update in updates {
            let source = if update.aur { "  (AUR)" } else { "" };
            let classes: &[&str] = match update.mark.as_str() {
                "care" => &["care"],
                "watched" => &["watched"],
                _ => &[],
            };
            let row = hbox(8);
            row.append(&elided(&format!("{}{source}", update.name), classes));
            row.append(&label(&format!("{} → {}", update.old, update.new), &["dim"]));
            list.append(&row);
        }
        body.append(&scroll_if(updates.len() > MAX_ROWS, list, MAX_ROWS as i32 * 26));
        if updates.iter().any(|update| update.mark == "watched") {
            let note = "Yellow: checked again after updating (system-update skill)";
            body.append(&wrapped(note, &["dim"]));
        }

        let buttons = even_row();
        let with_claude = button("Update with Claude", &["current"]);
        with_claude.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |_| {
                let (repo, claude) = (home("dev/surface-arch"), home(".local/bin/claude"));
                view.open_terminal(&["--directory", &repo, &claude, "update the system"]);
            }
        ));
        let in_terminal = button("Update in terminal", &[]);
        in_terminal.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |_| view.open_terminal(&[&script("update-check.sh")])
        ));
        for button in [with_claude, in_terminal] {
            button.set_can_focus(false);
            buttons.append(&button);
        }
        body.append(&buttons);
    }

    fn open_terminal(&self, args: &[&str]) {
        command::launch(&[&["kitty", "--title", "System update"], args].concat());
        self.popup.close();
    }

    fn footer(self: &Rc<Self>, report: Option<&Report>) -> gtk4::Box {
        let row = hbox(8);
        if self.checking.get() {
            row.append(&wrapped("Checking…", &["status"]));
            return row;
        }
        let now = glib::real_time() / 1_000_000;
        let checked = report.map(|report| format!("Checked {}", ago(report.checked, now)));
        row.append(&wrapped(&checked.unwrap_or_default(), &["status"]));
        let check = button("Check now", &["flat"]);
        check.set_can_focus(false);
        check.connect_clicked(glib::clone!(
            #[strong(rename_to = view)]
            self,
            move |_| view.check()
        ));
        row.append(&check);
        row
    }

    fn check(self: &Rc<Self>) {
        self.checking.set(true);
        self.refresh();
        let view = self.clone();
        glib::spawn_future_local(async move {
            command::run(&[&script("updates.sh")]).await;
            command::spawn(&["pkill", "-RTMIN+8", "-x", "waybar"]); // the bar shows it too
            view.checking.set(false);
            if !view.popup.is_closed() {
                view.refresh();
            }
        });
    }
}

fn attention(items: &[String]) -> gtk4::Box {
    let warnings = vbox(4);
    warnings.add_css_class("warn-box");
    warnings.append(&label("Needs care first", &["care"]));
    for item in items {
        warnings.append(&wrapped(&format!("⚠ {item}"), &["warn"]));
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_since_the_check() {
        let now = 1_800_000_000;
        assert_eq!(ago(now + 5, now), "just now");
        assert_eq!(ago(now - 59 * 60, now), "59 min ago");
        assert_eq!(ago(now - 90 * 60, now), "1 h ago");
        assert_eq!(ago(now - 23 * 3600, now), "23 h ago");
        assert!(!ago(now - 25 * 3600, now).contains("ago"));
    }

    #[test]
    fn reads_what_updates_sh_writes() {
        let report: Report = serde_json::from_str(
            r#"{"checked": 1, "attention": ["hyprland"], "reboot": {"installed": "2", "running": "1"},
                "updates": [{"name": "a", "old": "1", "new": "2", "aur": true, "mark": "care"}]}"#,
        )
        .unwrap();
        assert!(report.updates[0].aur && report.reboot.is_some());
        let empty = r#"{"checked": 1, "updates": [], "attention": [], "reboot": null}"#;
        assert!(serde_json::from_str::<Report>(empty).unwrap().reboot.is_none());
    }
}
