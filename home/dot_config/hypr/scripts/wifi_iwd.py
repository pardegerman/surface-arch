"""iwd over D-Bus, used by popup_wifi.py: networks, connecting with a
password agent, saved networks, captive-portal check and cleanup.

  python3 wifi_iwd.py --cleanup             forget networks unused for 30 days
                                            (wifi-cleanup.timer)
  python3 wifi_iwd.py --after-connect NAME  wait for internet, open a
                                            captive-portal login page

Saved networks marked "Keep" (home, office, hotspot) are never forgotten
by the cleanup; the list is ~/.config/wifi-menu/keep (one name per line,
not in the repo).
"""
import datetime as dt
import os
import subprocess
import time
import urllib.error
import urllib.request

import gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

IWD = "net.connman.iwd"
FORGET_DAYS = 30
KEEP_FILE = os.path.expanduser("~/.config/wifi-menu/keep")
PROBE_URL = "http://detectportal.firefox.com/success.txt"   # body "success"
PORTAL_FALLBACK = "http://neverssl.com/"

bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)


# ---------------------------------------------------------------- D-Bus helpers
def call(path, iface, method, args=None, timeout=30000):
    return bus.call_sync(IWD, path, iface, method, args, None,
                         Gio.DBusCallFlags.NONE, timeout, None).unpack()


def props(path, iface):
    """All properties at once; optional ones (KnownNetwork) are simply absent."""
    return call(path, "org.freedesktop.DBus.Properties", "GetAll",
                GLib.Variant("(s)", (iface,)))[0]


def set_prop(path, iface, prop, variant):
    call(path, "org.freedesktop.DBus.Properties", "Set",
         GLib.Variant("(ssv)", (iface, prop, variant)))


def objects():
    return call("/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects")[0]


def first_with(iface):
    for path, ifaces in objects().items():
        if f"{IWD}.{iface}" in ifaces:
            return path
    return None


def station_path():
    return first_with("Station")


def device_path():
    return first_with("Device")


def powered():
    dev = device_path()
    return bool(dev and props(dev, f"{IWD}.Device").get("Powered"))


def set_powered(on):
    set_prop(device_path(), f"{IWD}.Device", "Powered", GLib.Variant("b", on))


def scan():
    try:
        call(station_path(), f"{IWD}.Station", "Scan")
    except GLib.Error:
        pass                                    # already scanning, or off


def scanning():
    st = station_path()
    return bool(st and props(st, f"{IWD}.Station").get("Scanning"))


def networks():
    """Networks in range, strongest first:
    [dict(path, name, type, signal, known, connected)]"""
    st = station_path()
    if not st:
        return []
    sp = props(st, f"{IWD}.Station")
    cur = sp.get("ConnectedNetwork") if sp.get("State") == "connected" else None
    out = []
    for path, signal in call(st, f"{IWD}.Station", "GetOrderedNetworks")[0]:
        p = props(path, f"{IWD}.Network")
        kp = p.get("KnownNetwork")
        out.append(dict(path=path, name=p["Name"], type=p["Type"], signal=signal,
                        known=kp if kp and kp != "/" else None,
                        connected=(path == cur)))
    out.sort(key=lambda n: (not n["connected"], -n["signal"]))
    return out


def known_networks():
    """Saved networks, most recently used first."""
    out = []
    for path, ifaces in objects().items():
        k = ifaces.get(f"{IWD}.KnownNetwork")
        if k:
            out.append(dict(path=path, **k))
    return sorted(out, key=lambda k: k.get("LastConnectedTime", ""), reverse=True)


def set_autojoin(kpath, on):
    set_prop(kpath, f"{IWD}.KnownNetwork", "AutoConnect", GLib.Variant("b", on))


def forget(kpath):
    call(kpath, f"{IWD}.KnownNetwork", "Forget")


def disconnect():
    call(station_path(), f"{IWD}.Station", "Disconnect")


def bars(signal):          # signal: dBm * 100
    dbm = signal / 100
    return ["󰤟", "󰤢", "󰤥", "󰤨"][3 if dbm > -60 else 2 if dbm > -67 else 1 if dbm > -75 else 0]


def ago(iso):
    if not iso:
        return "never"
    t = dt.datetime.fromisoformat(iso.replace("Z", "+00:00"))
    d = (dt.datetime.now(dt.timezone.utc) - t).days
    return "today" if d == 0 else "yesterday" if d == 1 else f"{d} days ago"


def keep_set():
    try:
        return {line.strip() for line in open(KEEP_FILE) if line.strip()}
    except OSError:
        return set()


def save_keep(names):
    os.makedirs(os.path.dirname(KEEP_FILE), exist_ok=True)
    with open(KEEP_FILE, "w") as f:
        f.write("".join(n + "\n" for n in sorted(names)))


def notify(title, body="", urgency="normal"):
    subprocess.run(["notify-send", "-a", "Wi-Fi", "-u", urgency, title, body],
                   capture_output=True)


# ---------------------------------------------------------------- connecting
AGENT_XML = """<node><interface name="net.connman.iwd.Agent">
 <method name="Release"/>
 <method name="RequestPassphrase"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
 <method name="RequestPrivateKeyPassphrase"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
 <method name="RequestUserNameAndPassword"><arg type="o" direction="in"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
 <method name="RequestUserPassword"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
 <method name="Cancel"><arg type="s" direction="in"/></method>
</interface></node>"""
AGENT_PATH = "/surfacearch/wifi/agent"


def connect_async(net_path, password, done):
    """Connect without blocking the GTK main loop. iwd asks our agent for the
    password; it gets `password` once (a second request means it was wrong).
    done(error_or_None, wrong_password: bool) is called on the main loop."""
    state = {"asked": 0}

    def on_call(conn, sender, path, iface, method, params, inv):
        if method == "RequestPassphrase":
            state["asked"] += 1
            if password and state["asked"] == 1:
                inv.return_value(GLib.Variant("(s)", (password,)))
                return
        elif method in ("Release", "Cancel"):
            inv.return_value(None)
            return
        inv.return_dbus_error("net.connman.iwd.Agent.Error.Canceled", "Cancelled")

    info = Gio.DBusNodeInfo.new_for_xml(AGENT_XML).interfaces[0]
    reg = bus.register_object(AGENT_PATH, info, on_call, None, None)
    try:
        call("/net/connman/iwd", f"{IWD}.AgentManager", "RegisterAgent",
             GLib.Variant("(o)", (AGENT_PATH,)))
    except GLib.Error:
        pass

    def finish(src, res):
        err = None
        try:
            src.call_finish(res)
        except GLib.Error as e:
            err = e.message.split(":")[-1].strip()
        try:
            call("/net/connman/iwd", f"{IWD}.AgentManager", "UnregisterAgent",
                 GLib.Variant("(o)", (AGENT_PATH,)))
        except GLib.Error:
            pass
        bus.unregister_object(reg)
        done(err, state["asked"] > 1 or (err is not None and state["asked"] >= 1))

    bus.call(IWD, net_path, f"{IWD}.Network", "Connect", None, None,
             Gio.DBusCallFlags.NONE, 60000, None, finish)


# ---------------------------------------------------------------- captive portal
def probe():
    """'online', ('portal', url) or None (no answer yet)."""
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    try:
        r = urllib.request.build_opener(NoRedirect).open(PROBE_URL, timeout=5)
        body = r.read(200).decode(errors="replace")
        return "online" if body.strip() == "success" else ("portal", PORTAL_FALLBACK)
    except urllib.error.HTTPError as e:            # 30x from the portal
        loc = e.headers.get("Location") if 300 <= e.code < 400 else None
        return ("portal", loc or PORTAL_FALLBACK)
    except Exception:
        return None


def open_portal(url=PORTAL_FALLBACK):
    subprocess.Popen(["firefox", "--new-window", url], start_new_session=True,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def after_connect(name, wait=25):
    """Runs detached after a connect: wait for internet, open a login page."""
    end = time.time() + wait
    while time.time() < end:
        r = probe()
        if r == "online":
            notify(f"Connected to {name}", "Internet works.")
            return
        if isinstance(r, tuple):
            notify(f"{name} needs you to sign in", "Opening the network's login page.")
            open_portal(r[1])
            return
        time.sleep(2)
    notify(f"Connected to {name}", "But no internet yet. If there's a login page, "
           "tap the Wi-Fi icon → Sign-in page.")


# ---------------------------------------------------------------- cleanup
def cleanup():
    """Forget networks unused for FORGET_DAYS, except kept and connected ones."""
    keep = keep_set()
    current = next((n["name"] for n in networks() if n["connected"]), None) if powered() else None
    cutoff = dt.datetime.now(dt.timezone.utc) - dt.timedelta(days=FORGET_DAYS)
    gone = []
    for k in known_networks():
        last = k.get("LastConnectedTime")
        if k["Name"] in keep or k["Name"] == current or not last:
            continue
        if dt.datetime.fromisoformat(last.replace("Z", "+00:00")) < cutoff:
            forget(k["path"])
            gone.append(k["Name"])
    if gone:
        notify(f"Forgot {len(gone)} Wi-Fi network(s) unused for {FORGET_DAYS} days",
               ", ".join(gone))


if __name__ == "__main__":
    import sys
    if "--cleanup" in sys.argv:
        cleanup()
    elif "--after-connect" in sys.argv:
        after_connect(sys.argv[sys.argv.index("--after-connect") + 1])
