"""Power pop-up for the bar's power button (run by popups.py, rofi look).

Six big buttons. Lock, Sleep and Hibernate act at once (windows stay).
Log out, Restart and Shut down close everything, so they ask for a second
tap within 3 s: a stray touch can't end the session. Log out stops the
uwsm session properly (wlogout's "Exit" once killed Hyprland outright).
"""
import os
import subprocess

from popup_common import Popup, label, styled
from gi.repository import Gio, GLib, Gtk, GtkLayerShell

CONFIRM_MS = 3000
LOCK_DRAW_MS = 1500     # lock screen fully drawn (clock, date, status line)
LOCK_STATUS = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "lock-status")


def cover_attached():
    """Same test as lock-if-cover.sh: only then does the session lock."""
    try:
        return 'Name="Microsoft Surface Type Cover"' in open("/proc/bus/input/devices").read()
    except OSError:
        return True


def write_lock_status(text):
    """A line for the lock screen (hyprlock.conf); hypridle clears it on wake."""
    with open(LOCK_STATUS, "w") as f:
        f.write(text)

# (key, icon, label, command, needs a second tap)
ACTIONS = [
    ("lock", "󰌾", "Lock", ["loginctl", "lock-session"], False),
    ("sleep", "󰤄", "Sleep", ["systemctl", "suspend-then-hibernate"], False),
    ("hibernate", "󰋊", "Hibernate", ["systemctl", "hibernate"], False),
    ("logout", "󰍃", "Log out", ["uwsm", "stop"], True),
    ("reboot", "󰜉", "Restart", ["systemctl", "reboot"], True),
    ("poweroff", "󰐥", "Shut down", ["systemctl", "poweroff"], True),
]


class PowerPopup(Popup):
    def __init__(self):
        super().__init__("Power")
        self.armed = None                       # key waiting for its second tap
        self.buttons = {}
        grid = Gtk.Grid(column_homogeneous=True, row_spacing=8, column_spacing=8)
        for i, (key, icon, text, cmd, confirm) in enumerate(ACTIONS):
            b = styled(Gtk.Button(can_focus=False), "power")   # Enter does nothing
            v = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            v.add(label(icon, "icon", "big", xalign=0.5))
            caption = label(text, xalign=0.5)
            v.add(caption)
            b.add(v)
            b.connect("clicked", self.on_click, key, text, cmd, confirm, caption)
            self.buttons[key] = (b, caption, text)
            grid.attach(b, i % 3, i // 3, 1, 1)
        self.body.add(grid)
        self.hint = label("", "status", xalign=0.5)
        self.body.add(self.hint)

    def on_click(self, b, key, text, cmd, confirm, caption):
        if confirm and self.armed != key:
            self.disarm()
            self.armed = key
            styled(b, "confirm")
            caption.set_text("Tap again")
            self.hint.set_text(f"Tap again to {text.lower()}. Open windows will close.")
            GLib.timeout_add(CONFIRM_MS, lambda: self.alive and self.armed == key
                             and self.disarm() and False)
            return
        self.quit()                             # out of the way first (lock screen)
        delay = 150
        if key in ("sleep", "hibernate"):
            if cover_attached():
                # Lock first and give hyprlock time to draw everything: the
                # machine freezes the moment the session is locked, and the
                # frame on screen then stays (half-drawn) while hibernating.
                if key == "hibernate":
                    write_lock_status("Hibernating… saving your session")
                subprocess.run(["loginctl", "lock-session"])
                delay = LOCK_DRAW_MS
            elif key == "hibernate":            # tablet mode: no lock screen
                BusyOverlay("Hibernating…", "Saving your session. The screen goes off when done.")
        GLib.timeout_add(delay, lambda: subprocess.Popen(
            cmd, start_new_session=True, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL) and False)

    def disarm(self):
        if self.armed:
            b, caption, text = self.buttons[self.armed]
            b.get_style_context().remove_class("confirm")
            caption.set_text(text)
            self.hint.set_text("")
            self.armed = None
        return False


class BusyOverlay(Gtk.Window):
    """Full-screen "busy" message while the machine hibernates; closes when
    logind reports the wake-up (PrepareForSleep false), or after 3 min."""

    def __init__(self, title, detail):
        super().__init__()
        GtkLayerShell.init_for_window(self)
        GtkLayerShell.set_layer(self, GtkLayerShell.Layer.OVERLAY)
        GtkLayerShell.set_namespace(self, "quick-popup-busy")
        for edge in (GtkLayerShell.Edge.TOP, GtkLayerShell.Edge.BOTTOM,
                     GtkLayerShell.Edge.LEFT, GtkLayerShell.Edge.RIGHT):
            GtkLayerShell.set_anchor(self, edge, True)
        GtkLayerShell.set_exclusive_zone(self, -1)        # cover the bar too
        styled(self, "busy-overlay")
        card = styled(Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8,
                              halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER), "busy-card")
        card.add(label(title, xalign=0.5))
        card.add(label(detail, "dim", xalign=0.5))
        self.add(card)
        self.show_all()
        self.bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)
        self.sub = self.bus.signal_subscribe(
            "org.freedesktop.login1", "org.freedesktop.login1.Manager", "PrepareForSleep",
            "/org/freedesktop/login1", None, Gio.DBusSignalFlags.NONE, self.on_sleep)
        self.timer = GLib.timeout_add_seconds(180, self.on_timeout)

    def on_timeout(self):
        self.timer = None                                  # ends by returning False
        return self.close_overlay()

    def on_sleep(self, conn, sender, path, iface, signal, params):
        if not params.unpack()[0]:                         # False: woke up
            self.close_overlay()

    def close_overlay(self):
        if self.sub:
            self.bus.signal_unsubscribe(self.sub)
            self.sub = None
            if self.timer:
                GLib.source_remove(self.timer)
                self.timer = None
            self.destroy()
        return False
