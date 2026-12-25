#!/usr/bin/env python3
"""Wi-Fi pop-up for the bar's Wi-Fi icon (GTK3 + layer-shell, rofi look).

  wifi-popup.py                      the pop-up
  wifi-popup.py --after-connect NAME (internal) wait for internet, open a
                                     captive-portal login page if there is one
  wifi-popup.py --cleanup            forget saved networks unused for 30 days
                                     (wifi-cleanup.timer)

Networks in range as rows: tap to connect (a password field opens in place
when needed). The connected network shows Sign-in page / Disconnect /
Forget. A new network asks whether to join automatically next time (until
answered: no). "Saved networks" lists auto-join, Keep and Forget per network.
"""
import os
import subprocess
import sys

sys.dont_write_bytecode = True          # no __pycache__ next to the scripts
sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
import wifi_iwd as iwd  # noqa: E402

MAX_ROWS = 12


def cover_attached():
    try:
        return 'Name="Microsoft Surface Type Cover"' in open("/proc/bus/input/devices").read()
    except OSError:
        return True


def osk(show):
    subprocess.run(["pkill", "--signal", "USR2" if show else "USR1", "-x", "wvkbd-mobintl"],
                   capture_output=True)


def main_popup():
    from popup_common import Popup, label, run, styled   # pins GTK 3 first
    import gi
    gi.require_version("Pango", "1.0")
    from gi.repository import GLib, Gtk, Pango

    class WifiPopup(Popup):
        def __init__(self):
            super().__init__("Wi-Fi")
            self.switch = Gtk.Switch(active=iwd.powered(), valign=Gtk.Align.CENTER)
            self.switch.connect("notify::active", self.on_power)
            self.switch.set_no_show_all(True)       # visibility managed in refresh()
            self.titlebar.pack_end(self.switch, False, False, 0)
            self.view = "list"
            self.expanded = None        # network path with an open password field
            self.ask = None             # (known path, name): auto-join question
            self.status, self.status_cls = "", "status"
            self.osk_shown = False
            self.busy = False
            iwd.scan()
            self.ticks = 0
            GLib.timeout_add(1500, self.tick)
            self.refresh()

        # ---------------------------------------------------------- helpers
        def say(self, text, error=False):
            self.status, self.status_cls = text, "error" if error else "status"

        def quit(self, *a):
            if self.osk_shown:
                osk(False)
            super().quit()

        def tick(self):
            """Refresh once the background scan has finished (max ~12 s)."""
            self.ticks += 1
            if self.view == "list" and not self.expanded and not self.busy \
                    and iwd.powered() and not iwd.scanning():
                self.refresh()
                return False
            return self.ticks < 8

        # ---------------------------------------------------------- views
        def refresh(self):
            self.clear()
            if self.view == "saved":
                self.title.set_text("Saved networks")
                self.switch.set_visible(False)
                self.saved_view()
            else:
                self.title.set_text("Wi-Fi")
                self.switch.set_visible(True)
                self.list_view()
            self.body.show_all()
            self.resize(self.width, 1)              # shrink to fit the new content

        def list_view(self):
            if not iwd.powered():
                self.body.add(label("Wi-Fi is off", "status", xalign=0.5))
                return
            nets = iwd.networks()[:MAX_ROWS]
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
            for n in nets:
                box.add(self.network_row(n))
            if not nets:
                box.add(label("Looking for networks…", "status", xalign=0.5))
            self.body.add(self.scroll_if_long(box, len(nets), 6, 52))

            if self.ask:
                kpath, name = self.ask
                q = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
                q.add(label(f"Join “{name}” automatically next time?", wrap=True))
                hb = Gtk.Box(spacing=8, homogeneous=True)
                for text, on in (("Yes", True), ("No", False)):
                    b = styled(Gtk.Button(label=text), "small")
                    b.connect("clicked", self.answer_autojoin, kpath, on)
                    hb.add(b)
                q.add(hb)
                self.body.add(q)

            self.body.add(self.footer("Saved networks…", self.show_saved))

        def scroll_if_long(self, box, rows, max_rows, row_px):
            """Short lists as they are; longer ones scroll, max_rows tall."""
            if rows <= max_rows:
                return box
            sw = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
            sw.set_min_content_height(max_rows * row_px)
            sw.add(box)
            return sw

        def footer(self, link, cb):
            fb = Gtk.Box(spacing=8)
            st = label(self.status, self.status_cls, wrap=True)
            st.set_max_width_chars(28)
            fb.pack_start(st, True, True, 0)
            b = styled(Gtk.Button(label=link, valign=Gtk.Align.CENTER), "flat")
            b.connect("clicked", cb)
            fb.pack_end(b, False, False, 0)
            return fb

        def network_row(self, n):
            row = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
            b = styled(Gtk.Button(), "network")
            hb = Gtk.Box(spacing=10)
            hb.pack_start(label(iwd.bars(n["signal"]), "icon"), False, False, 0)
            name = label(n["name"])
            name.set_ellipsize(Pango.EllipsizeMode.END)
            hb.pack_start(name, True, True, 0)
            tag = ("connected" if n["connected"] else "saved" if n["known"]
                   else "open" if n["type"] == "open"
                   else "enterprise" if n["type"] == "8021x" else "")
            if tag:
                hb.pack_end(label(tag, "dim"), False, False, 0)
            b.add(hb)
            if n["connected"]:
                styled(b, "current")
            b.connect("clicked", self.on_network, n)
            row.add(b)

            if n["connected"]:
                acts = Gtk.Box(spacing=8, homogeneous=True)
                for text, cb, cls in (("Sign-in page", self.on_portal, "small"),
                                      ("Disconnect", self.on_disconnect, "small"),
                                      ("Forget", self.on_forget_current, "danger")):
                    a = styled(Gtk.Button(label=text), "small", cls)
                    a.connect("clicked", cb, n)
                    acts.add(a)
                row.add(acts)
            elif self.expanded == n["path"]:
                pw = Gtk.Box(spacing=8)
                e = Gtk.Entry(visibility=False, placeholder_text="Password", hexpand=True)
                e.set_input_purpose(Gtk.InputPurpose.PASSWORD)
                e.connect("activate", lambda w: self.do_connect(n, w.get_text()))
                e.connect("icon-press", lambda w, *a: w.set_visibility(not w.get_visibility()))
                e.set_icon_from_icon_name(Gtk.EntryIconPosition.SECONDARY, "view-reveal-symbolic")
                go = styled(Gtk.Button(label="Connect"), "small", "on")
                go.connect("clicked", lambda _b: self.do_connect(n, e.get_text()))
                pw.pack_start(e, True, True, 0)
                pw.pack_start(go, False, False, 0)
                row.add(pw)
                GLib.idle_add(e.grab_focus)
            return row

        def saved_view(self):
            keep = iwd.keep_set()
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
            for k in iwd.known_networks():
                r = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
                top = Gtk.Box(spacing=8)
                nm = label(k["Name"])
                nm.set_ellipsize(Pango.EllipsizeMode.END)
                top.pack_start(nm, True, True, 0)
                top.pack_end(label(f"used {iwd.ago(k.get('LastConnectedTime'))}", "dim"),
                             False, False, 0)
                r.add(top)
                hb = Gtk.Box(spacing=8, homogeneous=True)
                auto, kept = bool(k.get("AutoConnect")), k["Name"] in keep
                for text, on, cb in (("Auto-join", auto, self.toggle_auto),
                                     ("Keep", kept, self.toggle_keep),
                                     ("Forget", False, self.forget_saved)):
                    b = styled(Gtk.Button(label=("󰄬 " if on else "") + text), "small")
                    if on:
                        styled(b, "on")
                    if text == "Forget":
                        styled(b, "danger")
                    b.connect("clicked", cb, k)
                    hb.add(b)
                r.add(hb)
                box.add(r)
            if not box.get_children():
                box.add(label("No saved networks", "status", xalign=0.5))
            self.body.add(self.scroll_if_long(box, len(box.get_children()), 4, 72))
            self.say(f"Unused for {iwd.FORGET_DAYS} days: forgotten unless kept")
            self.body.add(self.footer("Back", self.show_list))

        # ---------------------------------------------------------- actions
        def on_power(self, sw, _p):
            if sw.get_active() != iwd.powered():
                iwd.set_powered(sw.get_active())
                if sw.get_active():
                    GLib.timeout_add(1500, lambda: (iwd.scan(), self.refresh()) and False)
                    self.ticks = 0
                    GLib.timeout_add(1500, self.tick)
                self.refresh()

        def on_network(self, _b, n):
            if n["connected"] or self.busy:
                return
            if n["type"] == "8021x" and not n["known"]:
                self.say("Enterprise network: needs a one-time setup file (ask Claude)", True)
            elif n["type"] == "open" or n["known"]:
                self.do_connect(n, None)
                return
            else:
                self.expanded = None if self.expanded == n["path"] else n["path"]
                if self.expanded and not cover_attached():
                    osk(True)
                    self.osk_shown = True
            self.refresh()

        def do_connect(self, n, password):
            self.busy = True
            self.say(f"Connecting to {n['name']}…")
            self.refresh()

            def done(err, wrong):
                self.busy = False
                if err:
                    self.say("Wrong password?" if wrong and password
                             else f"Couldn't connect: {err}", True)
                    self.refresh()
                    return
                self.expanded = None
                if self.osk_shown:
                    osk(False)
                    self.osk_shown = False
                if not n["known"]:
                    kpath = next((k["path"] for k in iwd.known_networks()
                                  if k["Name"] == n["name"]), None)
                    if kpath:
                        iwd.set_autojoin(kpath, False)    # until the question is answered
                        self.ask = (kpath, n["name"])
                self.say(f"Connected to {n['name']}. Checking internet…")
                subprocess.Popen([os.path.realpath(__file__), "--after-connect", n["name"]],
                                 start_new_session=True, stdout=subprocess.DEVNULL,
                                 stderr=subprocess.DEVNULL)
                self.refresh()

            iwd.connect_async(n["path"], password, done)

        def answer_autojoin(self, _b, kpath, on):
            iwd.set_autojoin(kpath, on)
            self.ask = None
            self.say("Will join automatically" if on else "Only when you choose it")
            self.refresh()

        def on_portal(self, _b, _n):
            iwd.open_portal()
            self.quit()

        def on_disconnect(self, _b, n):
            iwd.disconnect()
            self.say(f"Disconnected from {n['name']}")
            self.refresh()

        def on_forget_current(self, _b, n):
            iwd.forget(n["known"])
            self.say(f"Forgot {n['name']}")
            self.refresh()

        def show_saved(self, *a):
            self.view, self.expanded = "saved", None
            self.refresh()

        def show_list(self, *a):
            self.view = "list"
            self.say("")
            self.refresh()

        def toggle_auto(self, _b, k):
            iwd.set_autojoin(k["path"], not k.get("AutoConnect"))
            self.refresh()

        def toggle_keep(self, _b, k):
            keep = iwd.keep_set()
            iwd.save_keep(keep - {k["Name"]} if k["Name"] in keep else keep | {k["Name"]})
            self.refresh()

        def forget_saved(self, _b, k):
            iwd.forget(k["path"])
            self.refresh()

    run("wifi-popup", WifiPopup)


if __name__ == "__main__":
    if "--cleanup" in sys.argv:
        iwd.cleanup()
    elif "--after-connect" in sys.argv:
        iwd.after_connect(sys.argv[sys.argv.index("--after-connect") + 1])
    else:
        main_popup()
