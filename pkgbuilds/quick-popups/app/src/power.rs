//! Power: six big buttons. Lock, Sleep and Hibernate act at once (windows
//! stay). Log out, Restart and Shut down close everything, so they need a
//! second tap within 3 s: a stray touch can't end the session.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;

use crate::busy::Busy;
use crate::command;
use crate::popup::{Popup, centered, vbox};

const CONFIRM: Duration = Duration::from_secs(3);
/// Until the pop-up is out of the way.
const CLOSING: Duration = Duration::from_millis(150);
/// Until the pop-up has faded out completely, or the message in.
const FADING: Duration = Duration::from_millis(400);
/// Until the lock screen is fully drawn (clock, date).
const LOCK_DRAWN: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    AtOnce,
    /// Closes everything: needs a second tap.
    Confirm,
    Sleep,
    Hibernate,
}

struct Action {
    icon: &'static str,
    text: &'static str,
    command: &'static [&'static str],
    kind: Kind,
}

#[rustfmt::skip]
static ACTIONS: [Action; 6] = [
    Action { icon: "󰌾", text: "Lock", command: &["loginctl", "lock-session"], kind: Kind::AtOnce },
    Action { icon: "󰤄", text: "Sleep", command: &["systemctl", "suspend-then-hibernate"], kind: Kind::Sleep },
    Action { icon: "󰋊", text: "Hibernate", command: &["systemctl", "hibernate"], kind: Kind::Hibernate },
    // stops the uwsm session properly, instead of killing Hyprland
    Action { icon: "󰍃", text: "Log out", command: &["uwsm", "stop"], kind: Kind::Confirm },
    Action { icon: "󰜉", text: "Restart", command: &["systemctl", "reboot"], kind: Kind::Confirm },
    Action { icon: "󰐥", text: "Shut down", command: &["systemctl", "poweroff"], kind: Kind::Confirm },
];

/// The button waiting for its second tap.
struct Armed {
    action: &'static Action,
    button: gtk4::Button,
    caption: gtk4::Label,
}

struct View {
    popup: Rc<Popup>,
    hint: gtk4::Label,
    armed: RefCell<Option<Armed>>,
}

pub fn open() -> Rc<Popup> {
    let popup = Popup::new("Power");
    let view = Rc::new(View {
        popup: popup.clone(),
        hint: centered("", &["status"]),
        armed: RefCell::default(),
    });
    let grid = gtk4::Grid::builder()
        .column_homogeneous(true)
        .row_spacing(8)
        .column_spacing(8)
        .build();
    for (index, action) in (0..).zip(&ACTIONS) {
        let caption = centered(action.text, &[]);
        let content = vbox(4);
        content.append(&centered(action.icon, &["icon", "big"]));
        content.append(&caption);
        let button = gtk4::Button::builder()
            .child(&content)
            .css_classes(["power"])
            .can_focus(false) // Enter does nothing
            .build();
        button.connect_clicked(glib::clone!(
            #[strong]
            view,
            move |button| view.tapped(action, button, &caption)
        ));
        grid.attach(&button, index % 3, index / 3, 1, 1);
    }
    popup.body.append(&grid);
    popup.body.append(&view.hint);
    popup.connect_closed(glib::clone!(
        #[weak]
        view,
        move || drop(view.armed.take())
    ));
    popup.present();
    popup
}

impl View {
    fn is_armed(&self, action: &'static Action) -> bool {
        let armed = self.armed.borrow();
        armed.as_ref().is_some_and(|armed| std::ptr::eq(armed.action, action))
    }

    fn tapped(self: &Rc<Self>, action: &'static Action, button: &gtk4::Button, caption: &gtk4::Label) {
        if action.kind == Kind::Confirm && !self.is_armed(action) {
            self.arm(action, button, caption);
            return;
        }
        self.popup.close(); // out of the way first, for the lock screen
        glib::spawn_future_local(perform(action));
    }

    fn arm(self: &Rc<Self>, action: &'static Action, button: &gtk4::Button, caption: &gtk4::Label) {
        self.disarm();
        button.add_css_class("confirm");
        caption.set_text("Tap again");
        let what = action.text.to_lowercase();
        self.hint.set_text(&format!("Tap again to {what}. Open windows will close."));
        self.armed.replace(Some(Armed {
            action,
            button: button.clone(),
            caption: caption.clone(),
        }));
        let view = self.clone();
        self.popup.after(CONFIRM, move || {
            if view.is_armed(action) {
                view.disarm();
            }
        });
    }

    fn disarm(&self) {
        if let Some(armed) = self.armed.take() {
            armed.button.remove_css_class("confirm");
            armed.caption.set_text(armed.action.text);
            self.hint.set_text("");
        }
    }
}

async fn perform(action: &Action) {
    let mut busy = None;
    if action.kind == Kind::Hibernate {
        glib::timeout_future(FADING).await; // keep the pop-up out of the picture
        // also seen for a moment on waking
        let detail = "Saving or restoring your session. One moment…";
        busy = Some(Busy::show("Hibernation", detail).await);
        glib::timeout_future(FADING).await;
    }
    if matches!(action.kind, Kind::Sleep | Kind::Hibernate) && cover_attached() {
        // Lock first and give hyprlock time to draw everything: the machine
        // freezes the moment the session is locked, and a half-drawn lock
        // screen would be there on waking.
        command::run(&["loginctl", "lock-session"]).await;
        glib::timeout_future(LOCK_DRAWN).await;
    } else {
        glib::timeout_future(CLOSING).await;
    }
    let accepted = command::run(action.command).await;
    if let Some(busy) = busy
        && !accepted
    {
        busy.close(); // refused, so there will be no wake-up either
    }
}

/// Whether the Type Cover is on; the same test as lock-if-cover.sh, as only
/// then the session locks.
pub fn cover_attached() -> bool {
    std::fs::read_to_string("/proc/bus/input/devices")
        .map_or(true, |devices| devices.contains("Name=\"Microsoft Surface Type Cover\""))
}
