"""Shared frame for the bar's pop-ups (sound-popup.py, wifi-popup.py).

A centred layer-shell window styled like the rofi menus (rofi/config.rasi):
dark card, 2px yellow border, a title bar. Closes on Escape, when another
window takes focus, or when the same pop-up is launched again (a second tap
on its bar icon).
"""
import os
import signal

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell  # noqa: E402

CSS = b"""
* { font-family: "Fira Sans", "FiraCode Nerd Font Propo", sans-serif;
    font-size: 15px; font-weight: 600; color: #ebdbb2; }
window { background: transparent; }
.panel { background: #282828; border: 2px solid #d79921; border-radius: 10px;
         padding: 12px; }
.titlebar { background: #3c3836; border-radius: 8px; padding: 6px 12px;
            min-height: 34px; }
.titlebar > label { color: #d79921; }
.icon { font-family: "FiraCode Nerd Font Propo"; font-size: 22px; }
.dim, .dim label { color: #a89984; font-size: 13px; }
.status { color: #a89984; font-size: 13px; }
.error { color: #fb4934; font-size: 13px; }
button { background: #3c3836; border: none; border-radius: 8px;
         box-shadow: none; padding: 10px 12px; min-height: 28px; }
button:hover { background: #504945; }
button.current { background: #504945; }
button.current label { color: #d79921; }
button.on label { color: #d79921; }
button.flat { background: transparent; padding: 6px 8px; min-height: 0; }
button.flat label { color: #a89984; font-size: 13px; }
button.small { padding: 6px 10px; min-height: 0; }
button.small label { font-size: 13px; }
button.muted label, button.danger label { color: #fb4934; }
button.network { padding: 8px 12px; }
entry { background: #3c3836; border: 1px solid #504945; border-radius: 8px;
        padding: 8px 12px; min-height: 28px; box-shadow: none; caret-color: #d79921; }
entry:focus { border-color: #d79921; }
scale trough { background: #504945; border-radius: 6px; min-height: 12px; border: none; }
scale highlight { background: #d79921; border-radius: 6px; }
scale slider { background: #ebdbb2; border-radius: 14px; min-width: 28px;
               min-height: 28px; margin: -8px; border: none; box-shadow: none; }
scale.muted highlight { background: #665c54; }
switch { background: #504945; border: none; border-radius: 16px; min-height: 28px; }
switch:checked { background: #d79921; }
switch image { color: transparent; }
switch slider { background: #ebdbb2; border-radius: 14px; min-width: 28px;
                min-height: 28px; border: none; box-shadow: none; }
scrolledwindow, viewport { background: transparent; border: none; }
"""


def label(text, *classes, xalign=0.0, **kw):
    lbl = Gtk.Label(label=text, xalign=xalign, **kw)
    for c in classes:
        lbl.get_style_context().add_class(c)
    return lbl


def styled(widget, *classes):
    for c in classes:
        widget.get_style_context().add_class(c)
    return widget


class Popup(Gtk.Window):
    """Centred pop-up with a title bar; subclasses fill self.body."""

    width = 400

    def __init__(self, title):
        super().__init__()
        GtkLayerShell.init_for_window(self)
        GtkLayerShell.set_layer(self, GtkLayerShell.Layer.OVERLAY)
        GtkLayerShell.set_keyboard_mode(self, GtkLayerShell.KeyboardMode.ON_DEMAND)
        GtkLayerShell.set_namespace(self, "quick-popup")
        self.set_size_request(self.width, -1)
        self.connect("key-press-event", self._on_key)
        self.connect("focus-out-event", self._on_focus_out)
        self.keep_open = False          # e.g. while the on-screen keyboard is used

        self.panel = styled(Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12), "panel")
        self.add(self.panel)
        self.titlebar = styled(Gtk.Box(spacing=10), "titlebar")
        self.title = Gtk.Label(label=title, xalign=0)
        self.titlebar.pack_start(self.title, True, True, 0)
        self.panel.add(self.titlebar)
        self.body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        self.panel.add(self.body)

    def clear(self):
        for c in self.body.get_children():
            self.body.remove(c)

    def _on_key(self, _w, ev):
        if ev.keyval == Gdk.KEY_Escape:
            self.quit()
        return False

    def _on_focus_out(self, *a):
        if not self.keep_open:
            self.quit()

    def quit(self, *a):
        Gtk.main_quit()


def run(name, make):
    """Toggle the pop-up `name`: close it if it is open, else open make()."""
    pidfile = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), f"{name}.pid")
    try:
        os.kill(int(open(pidfile).read()), signal.SIGTERM)
        os.remove(pidfile)
        return
    except (OSError, ValueError):
        pass
    with open(pidfile, "w") as f:
        f.write(str(os.getpid()))
    try:
        prov = Gtk.CssProvider()
        prov.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(), prov, Gtk.STYLE_PROVIDER_PRIORITY_USER)
        win = make()
        win.show_all()
        try:
            gi.require_version("GLibUnix", "2.0")
            from gi.repository import GLibUnix
            GLibUnix.signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, Gtk.main_quit)
        except (ValueError, ImportError):
            GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, Gtk.main_quit)
        Gtk.main()
    finally:
        try:
            if int(open(pidfile).read()) == os.getpid():
                os.remove(pidfile)
        except (OSError, ValueError):
            pass
