"""Calendar pop-up for the bar's clock (run by popups.py, rofi look).

A month grid with ISO week numbers, weeks starting on Monday, today
marked in yellow; ‹ › change month, the title goes back to today.
"""
import calendar
import datetime as dt

from popup_common import Popup, label, styled
from gi.repository import Gtk

CSS_DAY = 44            # px: a touch-sized square per day


class CalendarPopup(Popup):
    def __init__(self):
        super().__init__("")
        today = dt.date.today()
        self.year, self.month = today.year, today.month

        # title bar: ‹  December 2026  ›   (tap the month to go back to today)
        prev = styled(Gtk.Button(label="‹"), "small", "nav")
        prev.connect("clicked", lambda _b: self.shift(-1))
        nxt = styled(Gtk.Button(label="›"), "small", "nav")
        nxt.connect("clicked", lambda _b: self.shift(1))
        self.month_btn = styled(Gtk.Button(), "flat", "month")
        self.month_btn.connect("clicked", lambda _b: self.go_today())
        self.titlebar.remove(self.title)
        self.titlebar.pack_start(prev, False, False, 0)
        self.titlebar.set_center_widget(self.month_btn)
        self.titlebar.pack_end(nxt, False, False, 0)

        self.date_line = label("", "dim", xalign=0.5)
        self.refresh()

    def shift(self, months):
        m = self.month - 1 + months
        self.year, self.month = self.year + m // 12, m % 12 + 1
        self.refresh()

    def go_today(self):
        t = dt.date.today()
        self.year, self.month = t.year, t.month
        self.refresh()

    def refresh(self):
        self.clear()
        today = dt.date.today()
        self.month_btn.set_label(dt.date(self.year, self.month, 1).strftime("%B %Y"))

        grid = Gtk.Grid(column_homogeneous=True, row_spacing=2, column_spacing=2)
        grid.attach(label("wk", "dim", "weekno", xalign=0.5), 0, 0, 1, 1)
        for i, name in enumerate(calendar.day_abbr):      # Monday first
            grid.attach(label(name[:2], "dim", "wd", xalign=0.5), i + 1, 0, 1, 1)

        weeks = calendar.Calendar(firstweekday=0).monthdatescalendar(self.year, self.month)
        for r, week in enumerate(weeks, start=1):
            wk = label(str(week[0].isocalendar()[1]), "dim", "weekno", xalign=0.5)
            grid.attach(wk, 0, r, 1, 1)
            for c, day in enumerate(week):
                cls = ["day"]
                if day.month != self.month:
                    cls.append("other")
                elif day == today:
                    cls.append("today")
                elif c >= 5:
                    cls.append("weekend")
                d = label(str(day.day), *cls, xalign=0.5)
                d.set_size_request(CSS_DAY, CSS_DAY - 8)
                grid.attach(d, c + 1, r, 1, 1)
        self.body.add(grid)

        self.date_line.set_text(today.strftime("Today: %A %-d %B, week ") +
                                str(today.isocalendar()[1]))
        self.body.add(self.date_line)
        self.body.show_all()
        self.resize(self.width, 1)
