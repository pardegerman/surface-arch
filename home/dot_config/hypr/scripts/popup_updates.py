"""Update pop-up for the bar's update icon (run by popups.py, rofi look).

Shows what updates.sh last found (~/.cache/updates-data.json): what needs
care first, a pending restart for a new kernel, the updates (packages the
system-update skill watches are marked). "Update with Claude" opens Claude
in the repo with "update the system" (the system-update skill);
"Update in terminal" opens the pre-update check with its do-it-yourself
path (update-check.sh). "Check now" re-runs updates.sh.
"""
import json
import os
import subprocess
import time

from popup_common import Popup, label, styled
import gi
gi.require_version("Pango", "1.0")
from gi.repository import GLib, Gtk, Pango  # noqa: E402

HOME = os.path.expanduser("~")
REPO = os.path.join(HOME, "dev/surface-arch")
SCRIPTS = os.path.join(HOME, ".config/hypr/scripts")
DATA = os.path.join(os.environ.get("XDG_CACHE_HOME", os.path.join(HOME, ".cache")),
                    "updates-data.json")
CONFIRM_MS = 3000
MAX_ROWS = 6


def load():
    try:
        with open(DATA) as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def ago(ts):
    m = int((time.time() - ts) // 60)
    if m < 1:
        return "just now"
    if m < 60:
        return f"{m} min ago"
    h = m // 60
    return f"{h} h ago" if h < 24 else time.strftime("%-d %b %H:%M", time.localtime(ts))


def launch(cmd):
    subprocess.Popen(cmd, start_new_session=True, stdout=subprocess.DEVNULL,
                     stderr=subprocess.DEVNULL)


class UpdatesPopup(Popup):
    def __init__(self):
        super().__init__("Updates")
        self.count = label("", xalign=1)
        self.titlebar.pack_end(self.count, False, False, 0)
        self.checking = False
        self.armed = False
        self.refresh()

    def refresh(self):
        self.clear()
        d = load()
        ups = (d or {}).get("updates", [])
        self.count.set_text(str(len(ups)) if ups else "")

        if d and d.get("attention"):
            box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            box.add(label("Needs care first", "warn-title"))
            for a in d["attention"]:
                box.add(label(f"⚠ {a}", "warn", wrap=True, max_width_chars=40))
            self.body.add(styled(box, "warn-box"))

        if d and d.get("reboot"):
            r = Gtk.Box(spacing=10)
            r.pack_start(label("󰜉", "icon"), False, False, 0)
            col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
            col.add(label("Restart to use the new kernel"))
            col.add(label(f"{d['reboot']['installed']} installed, "
                          f"{d['reboot']['running']} running", "dim"))
            r.pack_start(col, True, True, 0)
            self.restart_btn = styled(Gtk.Button(label="Restart", valign=Gtk.Align.CENTER,
                                                 can_focus=False), "small")
            self.restart_btn.connect("clicked", self.on_restart)
            r.pack_end(self.restart_btn, False, False, 0)
            self.body.add(r)

        if ups:
            lst = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            for u in ups:
                row = Gtk.Box(spacing=8)
                name = label(u["name"] + ("  (AUR)" if u.get("aur") else ""),
                             *(["care"] if u["mark"] == "care" else
                               ["watched"] if u["mark"] == "watched" else []))
                name.set_ellipsize(Pango.EllipsizeMode.END)
                row.pack_start(name, True, True, 0)
                row.pack_end(label(f"{u['old']} → {u['new']}", "dim", xalign=1), False, False, 0)
                lst.add(row)
            if len(ups) > MAX_ROWS:
                sw = Gtk.ScrolledWindow(hscrollbar_policy=Gtk.PolicyType.NEVER)
                sw.set_min_content_height(MAX_ROWS * 26)
                sw.add(lst)
                self.body.add(sw)
            else:
                self.body.add(lst)
            if any(u["mark"] == "watched" for u in ups):
                self.body.add(label("Yellow: checked again after updating (system-update skill)",
                                    "dim", wrap=True))

            btns = Gtk.Box(spacing=8, homogeneous=True)
            claude = styled(Gtk.Button(label="Update with Claude", can_focus=False), "current")
            claude.connect("clicked", self.with_claude)
            term = Gtk.Button(label="Update in terminal", can_focus=False)
            term.connect("clicked", self.in_terminal)
            btns.add(claude)
            btns.add(term)
            self.body.add(btns)
        elif d and not d.get("reboot"):
            self.body.add(label("Everything is up to date", "status", xalign=0.5))
        elif not d:
            self.body.add(label("Not checked yet", "status", xalign=0.5))

        fb = Gtk.Box(spacing=8)
        st = "Checking…" if self.checking else (f"Checked {ago(d['checked'])}" if d else "")
        fb.pack_start(label(st, "status"), True, True, 0)
        if not self.checking:
            b = styled(Gtk.Button(label="Check now", valign=Gtk.Align.CENTER, can_focus=False),
                       "flat")
            b.connect("clicked", self.check_now)
            fb.pack_end(b, False, False, 0)
        self.body.add(fb)
        self.body.show_all()
        self.resize(self.width, 1)

    # ---------------------------------------------------------- actions
    def with_claude(self, *a):
        claude = os.path.join(HOME, ".local/bin/claude")
        launch(["kitty", "--title", "System update", "--directory", REPO,
                claude, "update the system"])
        self.quit()

    def in_terminal(self, *a):
        launch(["kitty", "--title", "System update", os.path.join(SCRIPTS, "update-check.sh")])
        self.quit()

    def check_now(self, *a):
        self.checking = True
        self.refresh()
        proc = subprocess.Popen([os.path.join(SCRIPTS, "updates.sh")],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        def done(_pid, _status):
            subprocess.run(["pkill", "-RTMIN+8", "-x", "waybar"])   # bar shows it too
            self.checking = False
            if self.alive:
                self.refresh()
        GLib.child_watch_add(GLib.PRIORITY_DEFAULT, proc.pid, done)

    def on_restart(self, b):
        if not self.armed:
            self.armed = True
            styled(b, "danger-armed")
            b.set_label("Tap again")

            def disarm():
                if self.alive and self.armed:
                    self.armed = False
                    b.get_style_context().remove_class("danger-armed")
                    b.set_label("Restart")
                return False
            GLib.timeout_add(CONFIRM_MS, disarm)
            return
        self.quit()
        GLib.timeout_add(150, lambda: launch(["systemctl", "reboot"]) and False)
