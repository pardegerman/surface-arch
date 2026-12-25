#!/usr/bin/env python3
"""Wi-Fi menu (rofi) for iwd, opened from the waybar Wi-Fi icon.

  wifi-menu.py            the menu: networks in range, connect, saved networks
  wifi-menu.py --cleanup  forget saved networks unused for 30 days (timer)

Talks to iwd over D-Bus (as iwctl does). After connecting it checks for a
captive portal (hotel/airport sign-in page) and opens it in Firefox. New
networks ask whether to join automatically next time. Networks marked
"Keep" (home, office, hotspot) are never forgotten by the cleanup; the list
is in ~/.config/wifi-menu/keep (one name per line, not in the repo).
"""
import datetime as dt
import os
import subprocess
import sys
import time
import urllib.request

import gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

IWD = "net.connman.iwd"
FORGET_DAYS = 30
MAX_SHOWN = 7           # strongest networks listed; the rest under "More networks"
KEEP_FILE = os.path.expanduser("~/.config/wifi-menu/keep")
PROBE_URL = "http://detectportal.firefox.com/success.txt"   # body "success"
PORTAL_FALLBACK = "http://neverssl.com/"

ICON_BARS = ["󰤟", "󰤢", "󰤥", "󰤨"]
ICON = dict(lock="󰌾", ok="󰄬", rescan="󰑐", hidden="󰈈", saved="󰆓", off="󰖪",
            on="󰖩", portal="󰖟", disc="󰖪", back="󰁍", forget="󰆴", keep="󰐃",
            auto="󰑓", clean="󰃢", more="󰇘")

bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)


# ---------------------------------------------------------------- D-Bus helpers
def call(path, iface, method, args=None, timeout=30000):
    return bus.call_sync(IWD, path, iface, method, args, None,
                         Gio.DBusCallFlags.NONE, timeout, None).unpack()


def get(path, iface, prop):
    return call(path, "org.freedesktop.DBus.Properties", "Get",
                GLib.Variant("(ss)", (iface, prop)))[0]


def props(path, iface):
    """All properties at once; optional ones (KnownNetwork) are simply absent."""
    return call(path, "org.freedesktop.DBus.Properties", "GetAll",
                GLib.Variant("(s)", (iface,)))[0]


def known_path(net_path):
    kp = props(net_path, f"{IWD}.Network").get("KnownNetwork")
    return kp if kp and kp != "/" else None


def set_prop(path, iface, prop, variant):
    call(path, "org.freedesktop.DBus.Properties", "Set",
         GLib.Variant("(ssv)", (iface, prop, variant)))


def objects():
    return call("/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects")[0]


def station_path():
    for path, ifaces in objects().items():
        if f"{IWD}.Station" in ifaces:
            return path
    return None


def device_path():
    for path, ifaces in objects().items():
        if f"{IWD}.Device" in ifaces:
            return path
    return None


def known_networks():
    out = []
    for path, ifaces in objects().items():
        k = ifaces.get(f"{IWD}.KnownNetwork")
        if k:
            out.append(dict(path=path, **k))
    return out


# ---------------------------------------------------------------- small UI bits
def rofi(rows, prompt, lines=None, password=False, message=None):
    """Show rows, return the chosen index (or None). password=True: free text."""
    cmd = ["rofi", "-dmenu", "-i", "-p", prompt]
    width = 460
    if password:
        cmd += ["-password", "-theme-str",
                f"window {{ width: {width}px; }} listview {{ lines: 0; }}"]
    else:
        cmd += ["-no-custom", "-format", "i", "-theme-str",
                f"window {{ width: {width}px; }} listview {{ lines: {lines or min(len(rows), 10)}; }}"]
    if message:
        cmd += ["-mesg", message]
    r = subprocess.run(cmd, input="\n".join(rows), capture_output=True, text=True)
    if r.returncode != 0:
        return None
    out = r.stdout.rstrip("\n")
    return out if password else int(out)


def notify(title, body="", urgency="normal", replace=None):
    cmd = ["notify-send", "-a", "Wi-Fi", "-u", urgency, "-p"]
    if replace:
        cmd += ["-r", str(replace)]
    r = subprocess.run(cmd + [title, body], capture_output=True, text=True)
    return r.stdout.strip() or None


def bars(signal):          # signal: dBm * 100
    dbm = signal / 100
    return ICON_BARS[3 if dbm > -60 else 2 if dbm > -67 else 1 if dbm > -75 else 0]


def ago(iso):
    if not iso:
        return "never"
    t = dt.datetime.fromisoformat(iso.replace("Z", "+00:00"))
    d = (dt.datetime.now(dt.timezone.utc) - t).days
    return "today" if d == 0 else "yesterday" if d == 1 else f"{d} days ago"


def keep_set():
    try:
        return {l.strip() for l in open(KEEP_FILE) if l.strip()}
    except OSError:
        return set()


def save_keep(names):
    os.makedirs(os.path.dirname(KEEP_FILE), exist_ok=True)
    with open(KEEP_FILE, "w") as f:
        f.write("".join(n + "\n" for n in sorted(names)))


# ---------------------------------------------------------------- passphrase agent
AGENT_XML = """<node><interface name="net.connman.iwd.Agent">
 <method name="Release"/>
 <method name="RequestPassphrase"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
 <method name="RequestPrivateKeyPassphrase"><arg type="o" direction="in"/><arg type="s" direction="out"/></method>
 <method name="RequestUserNameAndPassword"><arg type="o" direction="in"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
 <method name="RequestUserPassword"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="out"/></method>
 <method name="Cancel"><arg type="s" direction="in"/></method>
</interface></node>"""
AGENT_PATH = "/surfacearch/wifimenu/agent"


class Agent:
    """Answers iwd's password questions with a rofi prompt."""

    def __init__(self, name):
        self.name, self.asked = name, 0
        info = Gio.DBusNodeInfo.new_for_xml(AGENT_XML).interfaces[0]
        self.reg = bus.register_object(AGENT_PATH, info, self.on_call, None, None)
        call("/net/connman/iwd", f"{IWD}.AgentManager", "RegisterAgent",
             GLib.Variant("(o)", (AGENT_PATH,)))

    def on_call(self, conn, sender, path, iface, method, params, inv):
        if method == "RequestPassphrase":
            self.asked += 1
            msg = None if self.asked == 1 else "That didn't work: wrong password?"
            pw = rofi([], f"Password for {self.name}", password=True, message=msg)
            if pw:
                inv.return_value(GLib.Variant("(s)", (pw,)))
                return
        if method in ("Release", "Cancel"):
            inv.return_value(None)
            return
        inv.return_dbus_error("net.connman.iwd.Agent.Error.Canceled", "Cancelled")

    def close(self):
        try:
            call("/net/connman/iwd", f"{IWD}.AgentManager", "UnregisterAgent",
                 GLib.Variant("(o)", (AGENT_PATH,)))
        except GLib.Error:
            pass
        bus.unregister_object(self.reg)


def connect_with_agent(name, method_call):
    """Run a (blocking) iwd connect while the agent can answer password requests."""
    agent, loop, result = Agent(name), GLib.MainLoop(), {}

    def done(src, res):
        try:
            src.call_finish(res)
            result["ok"] = True
        except GLib.Error as e:
            result["err"] = e.message
        loop.quit()

    method_call(done)
    loop.run()
    agent.close()
    return result.get("err")


# ---------------------------------------------------------------- captive portal
def probe():
    """'online', ('portal', url) or None (no answer)."""
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(NoRedirect)
    try:
        r = opener.open(PROBE_URL, timeout=5)
        body = r.read(200).decode(errors="replace")
        return "online" if body.strip() == "success" else ("portal", PORTAL_FALLBACK)
    except urllib.error.HTTPError as e:     # 30x from the portal
        loc = e.headers.get("Location")
        return ("portal", loc or PORTAL_FALLBACK) if 300 <= e.code < 400 else ("portal", PORTAL_FALLBACK)
    except Exception:
        return None


def check_portal(name, nid=None, wait=25):
    """After connecting: wait for internet; open the sign-in page if there is one."""
    end = time.time() + wait
    while time.time() < end:
        r = probe()
        if r == "online":
            notify(f"Connected to {name}", "Internet works.", replace=nid)
            return
        if isinstance(r, tuple):
            notify(f"{name} needs you to sign in", "Opening the network's login page.",
                   replace=nid)
            open_portal(r[1])
            return
        time.sleep(2)
    notify(f"Connected to {name}", "But no internet yet. If there's a login page, "
           "use “Open sign-in page” in the Wi-Fi menu.", replace=nid)


def open_portal(url=PORTAL_FALLBACK):
    subprocess.Popen(["firefox", "--new-window", url], start_new_session=True,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


# ---------------------------------------------------------------- actions
def connect(st, net_path, name, ntype, known):
    if ntype == "8021x" and not known:
        notify(f"{name} is an enterprise network",
               "It needs a one-time setup file in /var/lib/iwd (ask Claude).", "normal")
        return
    nid = notify(f"Connecting to {name}…")

    def start(cb):
        bus.call(IWD, net_path, f"{IWD}.Network", "Connect", None, None,
                 Gio.DBusCallFlags.NONE, 60000, None, cb)
    err = connect_with_agent(name, start)
    if err:
        short = err.split(":")[-1].strip()
        notify(f"Couldn't connect to {name}", short, "critical", replace=nid)
        return
    if not known:
        kpath = known_path(net_path)
        if kpath:
            ask_autojoin(kpath, name)
    check_portal(name, nid)


def ask_autojoin(kpath, name):
    i = rofi([f"{ICON['auto']}  Yes, join automatically",
              f"{ICON['disc']}  No, only when I choose it"],
             "Next time", message=f"Join <b>{GLib.markup_escape_text(name)}</b> automatically when it's in range?")
    set_prop(kpath, f"{IWD}.KnownNetwork", "AutoConnect", GLib.Variant("b", i == 0))


def connect_hidden(st):
    r = subprocess.run(["rofi", "-dmenu", "-p", "Hidden network name", "-theme-str",
                        "window { width: 460px; } listview { lines: 0; }"],
                       input="", capture_output=True, text=True)
    name = r.stdout.strip()
    if not name:
        return
    nid = notify(f"Connecting to {name}…")

    def start(cb):
        bus.call(IWD, st, f"{IWD}.Station", "ConnectHiddenNetwork",
                 GLib.Variant("(s)", (name,)), None, Gio.DBusCallFlags.NONE, 60000, None, cb)
    err = connect_with_agent(name, start)
    if err:
        notify(f"Couldn't connect to {name}", err.split(":")[-1].strip(), "critical", replace=nid)
        return
    for k in known_networks():
        if k["Name"] == name:
            ask_autojoin(k["path"], name)
    check_portal(name, nid)


def connected_menu(st, net_path, name):
    kpath = known_path(net_path)
    rows, acts = [f"{ICON['portal']}  Open sign-in page (captive portal)"], ["portal"]
    if kpath:
        auto = get(kpath, f"{IWD}.KnownNetwork", "AutoConnect")
        rows.append(f"{ICON['auto']}  Join automatically: {'on → turn off' if auto else 'off → turn on'}")
        acts.append("auto")
    rows += [f"{ICON['disc']}  Disconnect", f"{ICON['back']}  Back"]
    acts += ["disc", "back"]
    i = rofi(rows, name)
    if i is None:
        return
    a = acts[i]
    if a == "portal":
        open_portal()
    elif a == "auto":
        set_prop(kpath, f"{IWD}.KnownNetwork", "AutoConnect", GLib.Variant("b", not auto))
    elif a == "disc":
        call(st, f"{IWD}.Station", "Disconnect")
        notify(f"Disconnected from {name}", "It won't reconnect until you choose a network.")
    elif a == "back":
        main_menu()


def saved_menu():
    keep = keep_set()
    nets = sorted(known_networks(), key=lambda k: k.get("LastConnectedTime", ""), reverse=True)
    if not nets:
        notify("No saved networks")
        return
    rows = []
    for k in nets:
        flags = []
        if k["Name"] in keep:
            flags.append("kept")
        flags.append("auto" if k.get("AutoConnect") else "manual")
        rows.append(f"{ICON['keep'] if k['Name'] in keep else '   '}  {k['Name']}"
                    f"   ·  {', '.join(flags)}  ·  {ago(k.get('LastConnectedTime'))}")
    rows.append(f"{ICON['clean']}  Forget all unused for {FORGET_DAYS} days (except kept)")
    rows.append(f"{ICON['back']}  Back")
    i = rofi(rows, f"Saved networks ({len(nets)})", lines=min(len(rows), 12),
             message="Tap one to change or forget it")
    if i is None:
        return
    if i == len(rows) - 2:
        cleanup(interactive=True)
        return saved_menu()
    if i == len(rows) - 1:
        return main_menu()
    saved_item_menu(nets[i], keep)


def saved_item_menu(k, keep):
    name, kept, auto = k["Name"], k["Name"] in keep, bool(k.get("AutoConnect"))
    rows = [f"{ICON['auto']}  Join automatically: {'on → turn off' if auto else 'off → turn on'}",
            f"{ICON['keep']}  Keep (never auto-forget): {'on → turn off' if kept else 'off → turn on'}",
            f"{ICON['forget']}  Forget this network",
            f"{ICON['back']}  Back"]
    i = rofi(rows, name, message=f"Last used {ago(k.get('LastConnectedTime'))}")
    if i == 0:
        set_prop(k["path"], f"{IWD}.KnownNetwork", "AutoConnect", GLib.Variant("b", not auto))
    elif i == 1:
        save_keep(keep - {name} if kept else keep | {name})
    elif i == 2:
        call(k["path"], f"{IWD}.KnownNetwork", "Forget")
        notify(f"Forgot {name}")
    if i is not None:
        saved_menu()


def cleanup(interactive=False):
    keep = keep_set()
    st = station_path()
    current = None
    if st:
        cn = get(st, f"{IWD}.Station", "ConnectedNetwork") if \
            get(st, f"{IWD}.Station", "State") == "connected" else None
        current = get(cn, f"{IWD}.Network", "Name") if cn else None
    cutoff = dt.datetime.now(dt.timezone.utc) - dt.timedelta(days=FORGET_DAYS)
    gone = []
    for k in known_networks():
        last = k.get("LastConnectedTime")
        if k["Name"] in keep or k["Name"] == current or not last:
            continue
        if dt.datetime.fromisoformat(last.replace("Z", "+00:00")) < cutoff:
            call(k["path"], f"{IWD}.KnownNetwork", "Forget")
            gone.append(k["Name"])
    if gone:
        notify(f"Forgot {len(gone)} Wi-Fi network(s) unused for {FORGET_DAYS} days",
               ", ".join(gone))
    elif interactive:
        notify("Nothing to forget", f"Every saved network was used in the last {FORGET_DAYS} days, or is kept.")


def main_menu(show_all=False):
    dev = device_path()
    if not dev:
        notify("No Wi-Fi device found", urgency="critical")
        return
    if not get(dev, f"{IWD}.Device", "Powered"):
        i = rofi([f"{ICON['on']}  Turn Wi-Fi on"], "Wi-Fi is off")
        if i == 0:
            set_prop(dev, f"{IWD}.Device", "Powered", GLib.Variant("b", True))
            time.sleep(2)
            main_menu()
        return
    st = station_path()
    try:                                    # refresh in the background; iwd keeps the last results
        call(st, f"{IWD}.Station", "Scan")
    except GLib.Error:
        pass                                # already scanning
    state = get(st, f"{IWD}.Station", "State")
    cur = get(st, f"{IWD}.Station", "ConnectedNetwork") if state == "connected" else None

    nets = []
    for path, signal in call(st, f"{IWD}.Station", "GetOrderedNetworks")[0]:
        p = props(path, f"{IWD}.Network")
        kp = p.get("KnownNetwork")
        nets.append((path, p["Name"], p["Type"], signal, bool(kp and kp != "/")))
    nets.sort(key=lambda n: (n[0] != cur, -n[3]))

    rows, acts = [], []
    shown = nets if show_all else nets[:MAX_SHOWN]
    for path, name, ntype, signal, known in shown:
        tags = []
        if path == cur:
            tags.append(f"{ICON['ok']} connected")
        elif known:
            tags.append("saved")
        if ntype == "open":
            tags.append("open")
        elif ntype == "8021x":
            tags.append("enterprise")
        rows.append(f"{bars(signal)}  {name}" + (f"   ·  {' · '.join(tags)}" if tags else ""))
        acts.append(("net", path, name, ntype, known))
    if len(nets) > len(shown):
        rows.append(f"{ICON['more']}  More networks ({len(nets) - len(shown)} weaker)…")
        acts.append(("more",))
    rows += [f"{ICON['rescan']}  Rescan", f"{ICON['hidden']}  Hidden network…",
             f"{ICON['saved']}  Saved networks ({len(known_networks())})",
             f"{ICON['off']}  Turn Wi-Fi off"]
    acts += [("rescan",), ("hidden",), ("saved",), ("off",)]
    mesg = "Not connected" if not cur else None
    i = rofi(rows, "Wi-Fi", lines=min(len(rows), 12), message=mesg)
    if i is None:
        return
    a = acts[i]
    if a[0] == "net":
        _, path, name, ntype, known = a
        if path == cur:
            connected_menu(st, path, name)
        else:
            connect(st, path, name, ntype, known)
    elif a[0] == "rescan":
        subprocess.run(["notify-send", "-a", "Wi-Fi", "-t", "2000", "Scanning for networks…"])
        time.sleep(1)
        for _ in range(16):
            if not get(st, f"{IWD}.Station", "Scanning"):
                break
            time.sleep(0.5)
        main_menu()
    elif a[0] == "more":
        main_menu(show_all=True)
    elif a[0] == "hidden":
        connect_hidden(st)
    elif a[0] == "saved":
        saved_menu()
    elif a[0] == "off":
        set_prop(dev, f"{IWD}.Device", "Powered", GLib.Variant("b", False))
        notify("Wi-Fi off", "Turn it on again from the Wi-Fi icon.")


if __name__ == "__main__":
    if "--cleanup" in sys.argv:
        cleanup()
        sys.exit(0)
    # One menu at a time: a second tap on the icon closes the open one.
    if subprocess.run(["pgrep", "-x", "rofi"], capture_output=True).returncode == 0:
        subprocess.run(["pkill", "-x", "rofi"])
        sys.exit(0)
    main_menu()
