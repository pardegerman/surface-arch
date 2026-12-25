#!/usr/bin/env python3
"""Sound pop-up for the bar's volume icon (GTK3 + layer-shell, rofi look).

Mute button + volume slider, one button per usable output (speakers,
headphones, Bluetooth earbuds), microphone switch, and a link to the full
mixer. Uses pactl (PipeWire's Pulse interface). Frame: popup_common.py.
"""
import json
import os
import subprocess
import sys

sys.dont_write_bytecode = True          # no __pycache__ next to the scripts
sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
from popup_common import Popup, label, run, styled  # noqa: E402
from gi.repository import Gtk  # noqa: E402


def sh(*cmd):
    return subprocess.run(cmd, capture_output=True, text=True).stdout


def pactl_json(what):
    try:
        return json.loads(sh("pactl", "-f", "json", "list", what) or "[]")
    except json.JSONDecodeError:
        return []


def percent(dev):
    v = [int(x["value_percent"].rstrip("%")) for x in dev["volume"].values()]
    return round(sum(v) / len(v)) if v else 0


def outputs():
    """[(label, icon, sink, port, is_current)] for outputs you can use now."""
    default = sh("pactl", "get-default-sink").strip()
    out = []
    for s in pactl_json("sinks"):
        if s["name"].startswith("bluez_output"):
            out.append((s.get("description", "Bluetooth"), "󰂯", s["name"], None,
                        s["name"] == default))
            continue
        ports = [p for p in s.get("ports", []) if p.get("availability") != "not available"]
        builtin = "Built-in" in s.get("description", "")
        for p in ports or [{"name": None}]:
            pn = (p["name"] or "").lower()
            if "headphone" in pn:
                lbl, icon = "Headphones", "󰋋"
            elif builtin:
                lbl, icon = "Speakers", "󰓃"
            else:
                lbl, icon = s.get("description", s["name"]), "󰓃"
            cur = s["name"] == default and (p["name"] is None or s.get("active_port") == p["name"])
            out.append((lbl, icon, s["name"], p["name"], cur))
    return out


class SoundPopup(Popup):
    def __init__(self):
        super().__init__("Sound")
        self.refresh()

    def refresh(self):
        self.clear()
        default = sh("pactl", "get-default-sink").strip()
        sink = next((s for s in pactl_json("sinks") if s["name"] == default), None)
        if not sink:
            self.body.add(label("No sound output found", "status", xalign=0.5))
            self.body.show_all()
            return
        muted = sink["mute"]

        row = Gtk.Box(spacing=10)
        mute = Gtk.Button()
        mute.add(label("󰝟" if muted else "󰕾", "icon", xalign=0.5))
        if muted:
            styled(mute, "muted")
        mute.connect("clicked", self.toggle_mute)
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
        scale.set_value(min(percent(sink), 100))
        scale.set_draw_value(False)
        if muted:
            styled(scale, "muted")
        self.pct = label(f"{percent(sink)}%", width_chars=4)
        scale.connect("value-changed", self.set_volume)
        row.pack_start(mute, False, False, 0)
        row.pack_start(scale, True, True, 0)
        row.pack_start(self.pct, False, False, 0)
        self.body.add(row)

        outs = outputs()
        if len(outs) > 1:
            self.body.add(label("Output", "dim"))
        box = Gtk.FlowBox(selection_mode=Gtk.SelectionMode.NONE, column_spacing=8,
                          row_spacing=8, max_children_per_line=3)
        for lbl, icon, s, p, cur in outs:
            b = Gtk.Button()
            hb = Gtk.Box(spacing=8)
            hb.add(label(icon, "icon"))
            hb.add(label(lbl))
            b.add(hb)
            if cur:
                styled(b, "current")
            b.connect("clicked", self.choose_output, s, p)
            box.add(b)
        self.body.add(box)

        default_src = sh("pactl", "get-default-source").strip()
        src = next((s for s in pactl_json("sources") if s["name"] == default_src), None)
        if src:
            mic = Gtk.Box(spacing=10)
            mic.pack_start(label("󰍬", "icon"), False, False, 0)
            mic.pack_start(label("Microphone"), True, True, 0)
            sw = Gtk.Switch(active=not src["mute"], valign=Gtk.Align.CENTER)
            sw.connect("notify::active", lambda w, _p: subprocess.run(
                ["pactl", "set-source-mute", "@DEFAULT_SOURCE@", "0" if w.get_active() else "1"]))
            mic.pack_end(sw, False, False, 0)
            self.body.add(mic)

        more = styled(Gtk.Button(label="Sound settings…", halign=Gtk.Align.END), "flat")
        more.connect("clicked", self.open_mixer)
        self.body.add(more)
        self.body.show_all()
        self.resize(self.width, 1)

    def toggle_mute(self, *a):
        subprocess.run(["pactl", "set-sink-mute", "@DEFAULT_SINK@", "toggle"])
        self.refresh()

    def set_volume(self, scale):
        v = int(scale.get_value())
        self.pct.set_text(f"{v}%")
        subprocess.Popen(["pactl", "set-sink-volume", "@DEFAULT_SINK@", f"{v}%"])

    def choose_output(self, _b, sink, port):
        subprocess.run(["pactl", "set-default-sink", sink])
        if port:
            subprocess.run(["pactl", "set-sink-port", sink, port])
        for inp in pactl_json("sink-inputs"):          # move what's playing too
            subprocess.run(["pactl", "move-sink-input", str(inp["index"]), sink])
        self.refresh()

    def open_mixer(self, *a):
        subprocess.Popen(["pavucontrol"], start_new_session=True,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.quit()


if __name__ == "__main__":
    run("sound-popup", SoundPopup)
