"""Shared frame for the bar's pop-ups (popup_*.py, run by popups.py).

A centred layer-shell window styled like the rofi menus (rofi/config.rasi):
dark card, 2px yellow border, a title bar. Closes on Escape, on a tap or
click outside the card, or on a second tap of its bar icon (popups.py).
"""
import time

import cairo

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
/* no hover look: on the touchscreen the pointer stays where the last tap
   was, which made that button look selected */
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
button.icon-btn label { font-family: "FiraCode Nerd Font Propo"; font-size: 18px; }
/* power */
.busy-overlay { background: rgba(29, 32, 33, 0.85); }
.busy-card { background: #282828; border: 2px solid #d79921; border-radius: 10px;
             padding: 24px 32px; }
.busy-card label { font-size: 17px; }
.busy-card label.dim { font-size: 13px; }
button.power { padding: 14px 8px; }
.icon.big { font-size: 28px; }
button.power.confirm { background: #cc241d; }
button.power.confirm label { color: #fbf1c7; }
/* updates */
.warn-box { background: #3c3836; border-left: 3px solid #fe8019; border-radius: 8px;
            padding: 8px 12px; }
.warn-title { color: #fe8019; }
.warn { font-size: 13px; }
.care { color: #fe8019; }
.watched { color: #d79921; }
button.danger-armed { background: #cc241d; }
button.danger-armed label { color: #fbf1c7; }
/* calendar */
button.month label { color: #d79921; font-size: 15px; }
button.nav { padding: 2px 14px; }
button.nav label { color: #d79921; font-size: 20px; }
.day { border-radius: 8px; }
.day.today { background: #d79921; color: #282828; }
.day.weekend { color: #a89984; }
.day.other { color: #665c54; }
.weekno { color: #7c6f64; font-size: 12px; }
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


class Slider:
    """A Gtk.Scale whose value can also change from outside (keyboard keys)
    without echoing back through its own handler, and that is left alone
    while a finger or the mouse is on it."""

    def __init__(self, lo, hi, value, on_change):
        self.scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, lo, hi, 1)
        self.scale.set_draw_value(False)
        self.scale.set_value(value)
        self.held = False
        self.last_user = 0.0
        self.scale.connect("button-press-event", lambda *a: self._hold(True))
        self.scale.connect("button-release-event", lambda *a: self._hold(False))
        self.handler = self.scale.connect("value-changed", self._changed, on_change)

    def _hold(self, held):
        self.held = held
        self.last_user = time.monotonic()
        return False

    def _changed(self, scale, on_change):
        self.last_user = time.monotonic()
        on_change(int(scale.get_value()))

    def follow(self, value):
        """Show a value set elsewhere; True if the slider moved."""
        if self.held or time.monotonic() - self.last_user < 1.0:
            return False
        if round(self.scale.get_value()) == value:
            return False
        self.scale.handler_block(self.handler)
        self.scale.set_value(value)
        self.scale.handler_unblock(self.handler)
        return True


class Popup(Gtk.Window):
    """Centred pop-up with a title bar; subclasses fill self.body.
    Lives inside the popups.py service, which creates one per tap.

    Like rofi, the window covers the screen below the bar (transparent)
    with the card in the middle: a tap or click outside the card closes
    it; the bar stays usable (its icon toggles the pop-up).
    Not "close on focus loss": with follow_mouse, merely moving the mouse
    over another window took the focus and closed the pop-up."""

    width = 400

    def __init__(self, title):
        super().__init__()
        GtkLayerShell.init_for_window(self)
        GtkLayerShell.set_layer(self, GtkLayerShell.Layer.OVERLAY)
        GtkLayerShell.set_keyboard_mode(self, GtkLayerShell.KeyboardMode.ON_DEMAND)
        GtkLayerShell.set_namespace(self, "quick-popup")
        for edge in (GtkLayerShell.Edge.TOP, GtkLayerShell.Edge.BOTTOM,
                     GtkLayerShell.Edge.LEFT, GtkLayerShell.Edge.RIGHT):
            GtkLayerShell.set_anchor(self, edge, True)
        # exclusive zone left at 0: like rofi, the layer stays clear of the
        # bar (the bar keeps working) and the card is centred below it
        self.add_events(Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.TOUCH_MASK)
        self.connect("key-press-event", self._on_key)
        self.connect("button-press-event", self._on_press)
        self.connect("touch-event", self._on_press)
        self.alive = True
        self.on_close = None            # set by the service
        self.closed_by_focus = False    # (kept for popups.py; no longer set)
        self.outside_clicks = True

        self.panel = styled(Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12), "panel")
        self.panel.set_size_request(self.width, -1)
        self.panel.set_halign(Gtk.Align.CENTER)
        self.panel.set_valign(Gtk.Align.CENTER)
        self.panel.connect("size-allocate", lambda *a: self._apply_input_region())
        self.add(self.panel)
        self.titlebar = styled(Gtk.Box(spacing=10), "titlebar")
        self.title = Gtk.Label(label=title, xalign=0)
        self.titlebar.pack_start(self.title, True, True, 0)
        self.panel.add(self.titlebar)
        self.body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        self.panel.add(self.body)

    def resize(self, *a):
        """The window is full-screen and the card sizes itself; the pop-ups'
        old "shrink to fit" calls have nothing to do."""

    def clear(self):
        for c in self.body.get_children():
            self.body.remove(c)

    def every(self, ms, fn):
        """GLib timer that stops by itself once the pop-up has closed;
        fn returns True to keep running."""
        GLib.timeout_add(ms, lambda: self.alive and bool(fn()))

    def set_outside_clicks(self, on):
        """Off: only the card takes input (taps outside go through), e.g.
        while the on-screen keyboard, on a lower layer, is in use."""
        self.outside_clicks = on
        self._apply_input_region()

    def _apply_input_region(self):
        win = self.get_window()
        if not win:
            return
        if self.outside_clicks:                       # the whole screen
            rect = cairo.RectangleInt(0, 0, win.get_width(), win.get_height())
        else:                                         # only the card
            a = self.panel.get_allocation()
            rect = cairo.RectangleInt(a.x, a.y, a.width, a.height)
        win.input_shape_combine_region(cairo.Region(rect), 0, 0)

    def _on_key(self, _w, ev):
        if ev.keyval == Gdk.KEY_Escape:
            self.quit()
        return False

    def _on_press(self, _w, ev):
        """A press on the window itself, outside the card, closes it.
        (Presses on buttons, sliders, fields arrive from their own windows.)"""
        if ev.type == Gdk.EventType.TOUCH_BEGIN or ev.type == Gdk.EventType.BUTTON_PRESS:
            if Gtk.get_event_widget(ev) is self:
                a = self.panel.get_allocation()
                if not (a.x <= ev.x < a.x + a.width and a.y <= ev.y < a.y + a.height):
                    self.quit()
                    return True
        return False

    def quit(self, *a):
        """Close the pop-up (Escape, a tap outside, second tap, a button)."""
        if not self.alive:
            return
        self.alive = False
        try:
            self.cleanup()
        finally:
            self.destroy()
            if self.on_close:
                self.on_close(self)

    def cleanup(self):
        """Runs however the pop-up closes; override."""


def load_css():
    prov = Gtk.CssProvider()
    prov.load_from_data(CSS)
    Gtk.StyleContext.add_provider_for_screen(
        Gdk.Screen.get_default(), prov, Gtk.STYLE_PROVIDER_PRIORITY_USER)
