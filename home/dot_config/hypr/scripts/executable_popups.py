#!/usr/bin/env python3
"""The bar's pop-ups (sound, Wi-Fi, Bluetooth, battery,
calendar, power,
updates) in one resident program.

Runs as the user service quick-popups.service, started by D-Bus on the
first tap (~/.local/share/dbus-1/services/org.surfacearch.Popups.service),
so later taps open instantly. The bar icons call:

  busctl --user call org.surfacearch.Popups /org/surfacearch/Popups \\
      org.surfacearch.Popups Toggle s sound|wifi|bluetooth|battery|calendar|power|updates

Toggle opens that pop-up (closing any other) or closes it if it is open.
The pop-ups themselves: popup_sound.py, popup_wifi.py, popup_bluetooth.py,
popup_battery.py, popup_calendar.py, popup_power.py,
popup_updates.py;
their shared frame and style: popup_common.py.
"""
import os
import sys
import time
import traceback

sys.dont_write_bytecode = True          # no __pycache__ next to the scripts
sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))

from popup_common import load_css  # noqa: E402  (pins GTK 3)
from gi.repository import Gio, GLib, Gtk  # noqa: E402

BUS_NAME = "org.surfacearch.Popups"
OBJ_PATH = "/org/surfacearch/Popups"
XML = f"""<node><interface name="{BUS_NAME}">
  <method name="Toggle"><arg type="s" name="popup" direction="in"/></method>
</interface></node>"""


def make(name):
    """Import on first use, so a broken pop-up doesn't stop the others."""
    if name == "sound":
        from popup_sound import SoundPopup as P
    elif name == "wifi":
        from popup_wifi import WifiPopup as P
    elif name == "battery":
        from popup_battery import BatteryPopup as P
    elif name == "bluetooth":
        from popup_bluetooth import BluetoothPopup as P
    elif name == "power":
        from popup_power import PowerPopup as P
    elif name == "updates":
        from popup_updates import UpdatesPopup as P
    elif name == "calendar":
        from popup_calendar import CalendarPopup as P
    else:
        raise ValueError(f"unknown pop-up {name!r}")
    return P()


class Service:
    def __init__(self):
        self.open = None                # (name, window)
        self.last_closed = (None, 0.0)  # (name, time) of a focus-out close

    def toggle(self, name):
        if self.open:
            cur, win = self.open
            win.quit()
            if cur == name:
                return
        # A tap on the icon can steal focus first; that already closed this
        # pop-up, so the tap meant "close", not "open again".
        lname, t = self.last_closed
        if lname == name and time.monotonic() - t < 0.4:
            return
        try:
            win = make(name)
        except Exception:
            traceback.print_exc()
            return
        win.on_close = self.closed
        self.open = (name, win)
        win.show_all()

    def closed(self, win):
        if self.open and self.open[1] is win:
            if win.closed_by_focus:
                self.last_closed = (self.open[0], time.monotonic())
            self.open = None

    def on_call(self, conn, sender, path, iface, method, params, inv):
        if method == "Toggle":
            name = params.unpack()[0]
            inv.return_value(None)              # answer first: busctl returns at once
            GLib.idle_add(lambda: self.toggle(name) and False)
        else:
            inv.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method)


def main():
    load_css()
    svc = Service()
    info = Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0]

    def on_bus(conn, _name):
        conn.register_object(OBJ_PATH, info, svc.on_call, None, None)

    def on_lost(_conn, _name):
        print(f"{BUS_NAME} is taken (already running?)", file=sys.stderr)
        Gtk.main_quit()

    # object registered as soon as the bus connects, before the name is
    # taken, so the call that started us (D-Bus activation) finds it
    Gio.bus_own_name(Gio.BusType.SESSION, BUS_NAME, Gio.BusNameOwnerFlags.NONE,
                     on_bus, None, on_lost)
    Gtk.main()


if __name__ == "__main__":
    main()
