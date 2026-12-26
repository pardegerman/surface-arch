//! Calendar: a month grid with ISO week numbers, weeks starting on Monday,
//! today in yellow. ‹ › change month; tapping the month goes back to today.

use std::cell::Cell;
use std::rc::Rc;

use gtk4::glib::{self, DateTime};
use gtk4::prelude::*;

use crate::popup::{Popup, button, centered};

/// Pixels: a touch-sized cell per day.
const DAY_SIZE: (i32, i32) = (44, 36);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Month {
    year: i32,
    month: i32,
}

impl Month {
    fn current() -> Self {
        let (year, month, _) = today().ymd();
        Self { year, month }
    }

    fn shifted(self, months: i32) -> Self {
        let index = self.year * 12 + self.month - 1 + months;
        Self { year: index.div_euclid(12), month: index.rem_euclid(12) + 1 }
    }

    /// The first of the month. Dates here are noon UTC, clear of any
    /// daylight-saving change.
    fn first(self) -> DateTime {
        DateTime::from_utc(self.year, self.month, 1, 12, 0, 0.0)
            .expect("shifting by months stays far within GLib's years 1-9999")
    }

    /// Every week with a day in this month, as its Monday.
    fn mondays(self) -> Vec<DateTime> {
        let first = self.first();
        let start = plus_days(&first, 1 - first.day_of_week());
        let next = self.shifted(1).first();
        (0..6)
            .map(|week| plus_days(&start, week * 7))
            .take_while(|monday| *monday < next)
            .collect()
    }
}

fn plus_days(date: &DateTime, days: i32) -> DateTime {
    date.add_days(days).expect("a few days more is a valid date")
}

fn today() -> DateTime {
    DateTime::now_local().expect("the clock is set to a valid date")
}

pub fn open() -> Rc<Popup> {
    let popup = Popup::new("");
    popup.title.set_visible(false);
    let shown = Rc::new(Cell::new(Month::current()));

    let previous = button("‹", &["small", "nav"]);
    let month = button("", &["flat", "month"]);
    month.set_hexpand(true);
    month.set_halign(gtk4::Align::Center);
    let next = button("›", &["small", "nav"]);

    type Step = fn(Month) -> Month;
    let steps: [(&gtk4::Button, Step); 3] = [
        (&previous, |m| m.shifted(-1)),
        (&month, |_| Month::current()),
        (&next, |m| m.shifted(1)),
    ];
    for (button, step) in steps {
        popup.titlebar.append(button);
        button.connect_clicked(glib::clone!(
            #[strong]
            popup,
            #[strong]
            shown,
            #[weak]
            month,
            move |_| {
                shown.set(step(shown.get()));
                show(&popup, &month, shown.get());
            }
        ));
    }
    show(&popup, &month, shown.get());
    popup.present();
    popup
}

fn show(popup: &Popup, title: &gtk4::Button, month: Month) {
    let today = today();
    title.set_label(&month.first().format("%B %Y").unwrap_or_default());

    let grid = gtk4::Grid::builder()
        .column_homogeneous(true)
        .row_spacing(2)
        .column_spacing(2)
        .build();
    grid.attach(&centered("wk", &["dim", "weekno"]), 0, 0, 1, 1);
    for (column, name) in (1..).zip(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]) {
        grid.attach(&centered(name, &["dim"]), column, 0, 1, 1);
    }
    for (row, monday) in (1..).zip(month.mondays()) {
        let week = monday.week_of_year().to_string();
        grid.attach(&centered(&week, &["dim", "weekno"]), 0, row, 1, 1);
        for weekday in 0..7 {
            let date = plus_days(&monday, weekday);
            let class = if date.month() != month.month {
                "other"
            } else if date.ymd() == today.ymd() {
                "today"
            } else if weekday >= 5 {
                "weekend"
            } else {
                "workday"
            };
            let day = centered(&date.day_of_month().to_string(), &["day", class]);
            day.set_size_request(DAY_SIZE.0, DAY_SIZE.1);
            grid.attach(&day, weekday + 1, row, 1, 1);
        }
    }

    let line = today.format("Today: %A %-d %B, week %-V").unwrap_or_default();
    popup.clear();
    popup.body.append(&grid);
    popup.body.append(&centered(&line, &["dim"]));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weeks(year: i32, month: i32) -> Vec<(i32, (i32, i32, i32))> {
        let mondays = Month { year, month }.mondays();
        mondays.iter().map(|m| (m.week_of_year(), m.ymd())).collect()
    }

    #[test]
    fn months_wrap_around_the_year() {
        let december = Month { year: 2026, month: 12 };
        assert_eq!(december.shifted(1), Month { year: 2027, month: 1 });
        assert_eq!(december.shifted(-12), Month { year: 2025, month: 12 });
    }

    #[test]
    fn weeks_cover_the_month() {
        // starts on a Friday in 2026's last ISO week, 53
        let january = weeks(2027, 1);
        assert_eq!(january.first(), Some(&(53, (2026, 12, 28))));
        assert_eq!(january.last(), Some(&(4, (2027, 1, 25))));
        // exactly four weeks, and six
        assert_eq!(weeks(2027, 2).len(), 4);
        assert_eq!(weeks(2026, 8).len(), 6);
    }
}
