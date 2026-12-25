"""Battery pop-up for the bar's battery icon (GTK3 + layer-shell, rofi look).

Charge, state and time left (UPower), a screen brightness slider
(brightnessctl, allowed for the logged-in user through logind) and the
power profile (power-profiles-daemon). Frame: popup_common.py.
"""
import os
import subprocess

from popup_common import Popup, Slider, label, styled
from gi.repository import Gio, GLib, Gtk

MIN_BRIGHTNESS = 5          # %: never all the way to a black screen
PROFILES = [("power-saver", "󰌪", "Saver"),
            ("balanced", "󰾅", "Balanced"),
            ("performance", "󰓅", "Fast")]
UP_STATES = {1: "Charging", 2: "On battery", 3: "Empty", 4: "Full",
             5: "Plugged in, not charging", 6: "On battery"}


def battery():
    """UPower's combined battery: dict(Percentage, State, TimeToEmpty, ...)."""
    try:
        p = Gio.DBusProxy.new_for_bus_sync(
            Gio.BusType.SYSTEM, Gio.DBusProxyFlags.NONE, None, "org.freedesktop.UPower",
            "/org/freedesktop/UPower/devices/DisplayDevice",
            "org.freedesktop.UPower.Device", None)
        return {k: p.get_cached_property(k).unpack()
                for k in ("Percentage", "State", "TimeToEmpty", "TimeToFull", "EnergyRate")}
    except (GLib.Error, AttributeError):
        return None


def duration(sec):
    h, m = divmod(round(sec / 60), 60)
    return f"{h} h {m} min" if h else f"{m} min"


def battery_icon(pct, charging):
    if charging:
        return "󰂄"
    return ["󰁺", "󰁼", "󰁾", "󰂀", "󰂂", "󰁹"][min(int(pct // 20), 5)]


BACKLIGHT = next((os.path.join("/sys/class/backlight", d)
                  for d in sorted(os.listdir("/sys/class/backlight"))), None) \
    if os.path.isdir("/sys/class/backlight") else None


def brightness_now():
    """Current brightness in % straight from sysfs (cheap enough to poll)."""
    try:
        cur = int(open(f"{BACKLIGHT}/brightness").read())
        return round(cur * 100 / int(open(f"{BACKLIGHT}/max_brightness").read()))
    except (OSError, ValueError, TypeError):
        return None


def brightness():
    try:
        _dev, _cls, _cur, pct, _max = subprocess.run(
            ["brightnessctl", "-m", "info"], capture_output=True, text=True).stdout.strip().split(",")
        return int(pct.rstrip("%"))
    except ValueError:
        return None


def profile():
    return subprocess.run(["powerprofilesctl", "get"], capture_output=True,
                          text=True).stdout.strip()


class BatteryPopup(Popup):
    def __init__(self):
        super().__init__("Battery")
        self.charge = label("", xalign=1)
        self.titlebar.pack_end(self.charge, False, False, 0)
        self.refresh()
        self.every(10000, self.update_battery)
        self.every(300, self.follow_brightness)         # brightness keys

    def refresh(self):
        self.clear()

        # charge: big icon, state, time left, power draw
        row = Gtk.Box(spacing=12)
        self.bicon = label("", "icon", xalign=0.5)
        self.bicon.set_width_chars(2)
        row.pack_start(self.bicon, False, False, 0)
        col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        self.state = label("")
        self.detail = label("", "dim")
        col.add(self.state)
        col.add(self.detail)
        row.pack_start(col, True, True, 0)
        self.body.add(row)
        self.update_battery()

        # brightness
        b = brightness()
        if b is not None:
            self.body.add(label("Screen brightness", "dim"))
            br = Gtk.Box(spacing=10)
            br.pack_start(label("󰃠", "icon"), False, False, 0)
            self.bslider = Slider(MIN_BRIGHTNESS, 100, max(b, MIN_BRIGHTNESS), self.set_brightness)
            self.bpct = label(f"{b}%", width_chars=4)
            br.pack_start(self.bslider.scale, True, True, 0)
            br.pack_start(self.bpct, False, False, 0)
            self.body.add(br)

        # power profile
        cur = profile()
        if cur:
            self.body.add(label("Power mode", "dim"))
            pb = Gtk.Box(spacing=8, homogeneous=True)
            for name, icon, text in PROFILES:
                btn = Gtk.Button()
                v = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
                v.add(label(icon, "icon", xalign=0.5))
                v.add(label(text, xalign=0.5))
                btn.add(v)
                if name == cur:
                    styled(btn, "current")
                btn.connect("clicked", self.set_profile, name)
                pb.add(btn)
            self.body.add(pb)

        self.body.show_all()
        self.resize(self.width, 1)

    def update_battery(self):
        bat = battery()
        if not bat:
            self.state.set_text("No battery information")
            return True
        pct, st = bat["Percentage"], bat["State"]
        self.charge.set_text(f"{pct:.0f}%")
        self.bicon.set_text(battery_icon(pct, st == 1))
        self.state.set_text(UP_STATES.get(st, "Battery"))
        if st == 1 and bat["TimeToFull"]:
            detail = f"Full in {duration(bat['TimeToFull'])}"
        elif st in (2, 6) and bat["TimeToEmpty"]:
            detail = f"{duration(bat['TimeToEmpty'])} left"
        else:
            detail = ""
        if bat["EnergyRate"] and st in (1, 2, 6):
            detail += f"{'  ·  ' if detail else ''}{bat['EnergyRate']:.1f} W"
        self.detail.set_text(detail)
        return True                             # keep the 10 s timer running

    def follow_brightness(self):
        b = brightness_now()
        if b is not None and getattr(self, "bslider", None) and self.bslider.follow(max(b, MIN_BRIGHTNESS)):
            self.bpct.set_text(f"{b}%")
        return True

    def set_brightness(self, v):
        self.bpct.set_text(f"{v}%")
        subprocess.Popen(["brightnessctl", "-q", "set", f"{v}%"])

    def set_profile(self, _b, name):
        subprocess.run(["powerprofilesctl", "set", name], capture_output=True)
        self.refresh()

