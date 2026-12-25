"""Bluetooth pop-up for the bar's Bluetooth icon (run by popups.py, rofi look).

On/off switch (rfkill + adapter power, as blueman did), paired devices
(tap to connect or disconnect, battery level, forget), and "Add a device":
a 20 s search, tap a device to pair, trust and connect it. Pairing uses a
NoInputNoOutput agent registered only for the attempt ("just works", what
earbuds and headsets use; asks for no PIN). BlueZ over D-Bus.
"""
import subprocess

from popup_common import Popup, label, styled
import gi
gi.require_version("Pango", "1.0")
from gi.repository import Gio, GLib, Gtk, Pango  # noqa: E402

BLUEZ = "org.bluez"
SEARCH_SECONDS = 20
AGENT_PATH = "/surfacearch/bluetooth/agent"
AGENT_XML = """<node><interface name="org.bluez.Agent1">
 <method name="Release"/>
 <method name="RequestPinCode"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
 <method name="DisplayPinCode"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
 <method name="RequestPasskey"><arg type="o" direction="in"/><arg type="u" direction="out"/></method>
 <method name="DisplayPasskey"><arg type="o" direction="in"/><arg type="u" direction="in"/><arg type="q" direction="in"/></method>
 <method name="RequestConfirmation"><arg type="o" direction="in"/><arg type="u" direction="in"/></method>
 <method name="RequestAuthorization"><arg type="o" direction="in"/></method>
 <method name="AuthorizeService"><arg type="o" direction="in"/><arg type="s" direction="in"/></method>
 <method name="Cancel"/>
</interface></node>"""

ICONS = {"audio-headset": "󰋋", "audio-headphones": "󰋋", "audio-card": "󰓃",
         "input-keyboard": "󰌌", "input-mouse": "󰍽", "input-gaming": "󰊴",
         "input-tablet": "󰓶", "phone": "󰏲", "computer": "󰟀"}

bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)


# ---------------------------------------------------------------- BlueZ helpers
def call(path, iface, method, args=None, timeout=10000):
    return bus.call_sync(BLUEZ, path, iface, method, args, None,
                         Gio.DBusCallFlags.NONE, timeout, None).unpack()


def call_async(path, iface, method, done, timeout=40000):
    """done(error message or None) on the main loop."""
    def finish(src, res):
        try:
            src.call_finish(res)
            done(None)
        except GLib.Error as e:
            done(e.message.split(":")[-1].strip() or e.message)
    bus.call(BLUEZ, path, iface, method, None, None, Gio.DBusCallFlags.NONE,
             timeout, None, finish)


def objects():
    try:
        return call("/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects")[0]
    except GLib.Error:
        return {}                               # bluetoothd not running


def adapter():
    """(path, properties) of the first adapter, or (None, {})."""
    for path, ifaces in objects().items():
        if "org.bluez.Adapter1" in ifaces:
            return path, ifaces["org.bluez.Adapter1"]
    return None, {}


def devices():
    """[dict(path, name, icon, paired, connected, battery)], named ones only."""
    out = []
    for path, ifaces in objects().items():
        d = ifaces.get("org.bluez.Device1")
        if not d or not d.get("Name"):
            continue                            # nameless beacons, TVs' MACs
        out.append(dict(path=path, name=d.get("Alias") or d["Name"],
                        icon=ICONS.get(d.get("Icon", ""), "󰂯"),
                        paired=bool(d.get("Paired")), connected=bool(d.get("Connected")),
                        rssi=d.get("RSSI"),
                        battery=ifaces.get("org.bluez.Battery1", {}).get("Percentage")))
    return out


def rfkill_blocked():
    r = subprocess.run(["rfkill", "-n", "-o", "SOFT", "list", "bluetooth"],
                       capture_output=True, text=True).stdout.split()
    return "blocked" in r


def powered():
    path, props = adapter()
    return bool(path and props.get("Powered")) and not rfkill_blocked()


def set_power(on):
    """On: lift the radio block, then power the adapter. Off: both back."""
    if on:
        subprocess.run(["rfkill", "unblock", "bluetooth"], capture_output=True)
        for _ in range(20):                     # the adapter reappears after unblock
            path, _p = adapter()
            if path:
                break
            GLib.usleep(100000)
    path, _p = adapter()
    if path:
        try:
            call(path, "org.freedesktop.DBus.Properties", "Set",
                 GLib.Variant("(ssv)", ("org.bluez.Adapter1", "Powered", GLib.Variant("b", on))))
        except GLib.Error:
            pass
    if not on:
        subprocess.run(["rfkill", "block", "bluetooth"], capture_output=True)


# ---------------------------------------------------------------- the pop-up
class BluetoothPopup(Popup):
    def __init__(self):
        super().__init__("Bluetooth")
        self.switch = Gtk.Switch(active=powered(), valign=Gtk.Align.CENTER)
        self.switch.connect("notify::active", self.on_power)
        self.titlebar.pack_end(self.switch, False, False, 0)
        self.searching = False
        self.busy = None                        # device path being worked on
        self.status, self.status_cls = "", "status"
        self.shown = None
        self.pending = False
        self.agent = None
        self.sub = bus.signal_subscribe(BLUEZ, None, None, None, None,
                                        Gio.DBusSignalFlags.NONE, self.on_signal)
        self.refresh()

    def say(self, text, error=False):
        self.status, self.status_cls = text, "error" if error else "status"

    # ---------------------------------------------------------- live updates
    def on_signal(self, *a):
        if self.alive and not self.pending:
            self.pending = True                 # one check per burst (search = many)
            self.every(400, self.sync)

    def snapshot(self):
        return (powered(), tuple((d["path"], d["name"], d["paired"], d["connected"],
                                  d["battery"]) for d in devices()))

    def sync(self):
        self.pending = False
        if self.snapshot() != self.shown:
            self.refresh()
        return False

    # ---------------------------------------------------------- views
    def refresh(self):
        self.clear()
        self.shown = self.snapshot()
        on = self.shown[0]
        if self.switch.get_active() != on:
            self.switch.handler_block_by_func(self.on_power)
            self.switch.set_active(on)
            self.switch.handler_unblock_by_func(self.on_power)
        if not on:
            self.body.add(label("Bluetooth is off", "status", xalign=0.5))
            self.searching = False
        else:
            devs = devices()
            paired = sorted((d for d in devs if d["paired"]),
                            key=lambda d: (not d["connected"], d["name"].lower()))
            if paired:
                self.body.add(label("My devices", "dim"))
                for d in paired:
                    self.body.add(self.device_row(d))
            new = sorted((d for d in devs if not d["paired"] and d["rssi"] is not None),
                         key=lambda d: -(d["rssi"] or -999))[:5]
            if self.searching or new:
                self.body.add(label("New devices" + ("  (searching…)" if self.searching else ""), "dim"))
                for d in new:
                    self.body.add(self.device_row(d))
                if self.searching and not new:
                    self.body.add(label("Put the device in pairing mode", "status", xalign=0.5))
            elif not paired:
                self.body.add(label("No devices yet", "status", xalign=0.5))

        fb = Gtk.Box(spacing=8)
        st = label(self.status, self.status_cls, wrap=True)
        st.set_max_width_chars(26)
        fb.pack_start(st, True, True, 0)
        if on and not self.searching:
            b = styled(Gtk.Button(label="Add a device…", valign=Gtk.Align.CENTER), "flat")
            b.connect("clicked", self.search)
            fb.pack_end(b, False, False, 0)
        self.body.add(fb)
        self.body.show_all()
        self.resize(self.width, 1)

    def device_row(self, d):
        row = Gtk.Box(spacing=6)
        b = styled(Gtk.Button(), "network")
        hb = Gtk.Box(spacing=10)
        hb.pack_start(label(d["icon"], "icon"), False, False, 0)
        name = label(d["name"])
        name.set_ellipsize(Pango.EllipsizeMode.END)
        hb.pack_start(name, True, True, 0)
        if self.busy == d["path"]:
            tag = "…"
        elif d["connected"]:
            tag = "connected" + (f" · {d['battery']}%" if d["battery"] is not None else "")
        elif not d["paired"]:
            tag = "pair"
        else:
            tag = ""
        if tag:
            hb.pack_end(label(tag, "dim"), False, False, 0)
        b.add(hb)
        if d["connected"]:
            styled(b, "current")
        b.connect("clicked", self.on_device, d)
        row.pack_start(b, True, True, 0)
        if d["paired"]:
            f = styled(Gtk.Button(label="󰆴"), "small", "danger", "icon-btn")
            f.connect("clicked", self.forget, d)
            row.pack_end(f, False, False, 0)
        return row

    # ---------------------------------------------------------- actions
    def on_power(self, sw, _p):
        set_power(sw.get_active())
        self.say("")
        self.refresh()

    def search(self, *a):
        path, _p = adapter()
        try:
            call(path, "org.bluez.Adapter1", "StartDiscovery")
        except GLib.Error as e:
            self.say(f"Couldn't search: {e.message.split(':')[-1].strip()}", True)
            self.refresh()
            return
        self.searching = True
        self.say("")
        self.refresh()
        self.every(SEARCH_SECONDS * 1000, lambda: self.stop_search() and False)

    def stop_search(self):
        if self.searching:
            self.searching = False
            path, _p = adapter()
            try:
                call(path, "org.bluez.Adapter1", "StopDiscovery")
            except (GLib.Error, TypeError):
                pass
            if self.alive:
                self.refresh()

    def on_device(self, _b, d):
        if self.busy:
            return
        self.busy = d["path"]
        if d["connected"]:
            self.say(f"Disconnecting {d['name']}…")
            call_async(d["path"], "org.bluez.Device1", "Disconnect",
                       lambda err: self.finished(d, err, "Disconnected"))
        elif d["paired"]:
            self.say(f"Connecting {d['name']}…")
            call_async(d["path"], "org.bluez.Device1", "Connect",
                       lambda err: self.finished(d, err, "Connected"))
        else:
            self.say(f"Pairing with {d['name']}…")
            self.stop_search()                  # searching slows pairing down
            self.register_agent()
            call_async(d["path"], "org.bluez.Device1", "Pair", lambda err: self.paired(d, err))
        self.refresh()

    def paired(self, d, err):
        self.unregister_agent()
        if err and "Already" not in err:
            self.finished(d, err, "")
            return
        try:                                    # reconnect by itself next time
            call(d["path"], "org.freedesktop.DBus.Properties", "Set",
                 GLib.Variant("(ssv)", ("org.bluez.Device1", "Trusted", GLib.Variant("b", True))))
        except GLib.Error:
            pass
        self.say(f"Paired. Connecting {d['name']}…")
        if self.alive:
            self.refresh()
        call_async(d["path"], "org.bluez.Device1", "Connect",
                   lambda err: self.finished(d, err, "Connected"))

    def finished(self, d, err, ok_text):
        self.busy = None
        if not self.alive:
            return
        if err:
            self.say(f"{d['name']}: {err}", True)
        else:
            self.say(f"{ok_text} {d['name']}" if ok_text else "")
        self.refresh()

    def forget(self, _b, d):
        path, _p = adapter()
        try:
            call(path, "org.bluez.Adapter1", "RemoveDevice", GLib.Variant("(o)", (d["path"],)))
            self.say(f"Forgot {d['name']}")
        except GLib.Error as e:
            self.say(f"Couldn't forget: {e.message.split(':')[-1].strip()}", True)
        self.refresh()

    # ---------------------------------------------------------- pairing agent
    def register_agent(self):
        def on_call(conn, sender, path, iface, method, params, inv):
            if method == "RequestPinCode":
                inv.return_value(GLib.Variant("(s)", ("0000",)))   # old headsets
            elif method == "RequestPasskey":
                inv.return_value(GLib.Variant("(u)", (0,)))
            else:                               # confirm/authorize: the user tapped it
                inv.return_value(None)
        info = Gio.DBusNodeInfo.new_for_xml(AGENT_XML).interfaces[0]
        try:
            self.agent = bus.register_object(AGENT_PATH, info, on_call, None, None)
            call("/org/bluez", "org.bluez.AgentManager1", "RegisterAgent",
                 GLib.Variant("(os)", (AGENT_PATH, "NoInputNoOutput")))
        except GLib.Error:
            pass

    def unregister_agent(self):
        if self.agent is None:
            return
        try:
            call("/org/bluez", "org.bluez.AgentManager1", "UnregisterAgent",
                 GLib.Variant("(o)", (AGENT_PATH,)))
        except GLib.Error:
            pass
        bus.unregister_object(self.agent)
        self.agent = None

    def cleanup(self):
        bus.signal_unsubscribe(self.sub)
        self.stop_search()
        # a pairing still running keeps its agent until it finishes (paired())
