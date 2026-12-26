//! A full-screen message over a blurred picture of the desktop, while the
//! machine hibernates. A layer rule in hyprland.lua (above_lock) keeps it
//! over the lock screen, which locks underneath as usual: when the message
//! goes away on waking, that is what's there.
//!
//! The screen is saved with everything else, so on waking the message is back
//! until we run again and take it away. Its text must be true both times.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use gtk4_layer_shell::{Edge, Layer, LayerShell};

use crate::command;
use crate::dbus::system_bus;
use crate::popup::{centered, vbox};

/// The message goes away by itself, should waking go unnoticed.
const LONGEST: Duration = Duration::from_secs(180);

/// How often to look whether the machine has slept, and the jump of the
/// clock that shows it (in microseconds).
const WAKE_CHECK: Duration = Duration::from_millis(100);
const WAKE_JUMP: i64 = 2_000_000;

/// The time of day, less the time spent running: constant, except that it
/// jumps ahead by the time spent asleep.
fn time_not_running() -> i64 {
    glib::real_time() - glib::monotonic_time()
}

pub struct Busy {
    window: gtk4::Window,
    waking: RefCell<Option<gio::SignalSubscription>>,
    closed: Cell<bool>,
}

impl Busy {
    /// Shows the message until the machine wakes up, or `close`.
    pub async fn show(title: &str, detail: &str) -> Rc<Self> {
        let window = gtk4::Window::new();
        window.add_css_class("quick-popup");
        window.add_css_class("busy");
        window.init_layer_shell();
        window.set_layer(Layer::Overlay);
        window.set_namespace(Some("quick-popup-busy"));
        window.set_exclusive_zone(-1); // cover the bar too
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true);
        }
        let card = vbox(8);
        card.add_css_class("busy-card");
        card.set_halign(gtk4::Align::Center);
        card.set_valign(gtk4::Align::Center);
        card.append(&centered(title, &["busy-title"]));
        card.append(&centered(detail, &["dim"]));
        let layers = gtk4::Overlay::new();
        // without a picture, the window's plain background shows
        if let Some(desktop) = blurred_desktop().await {
            let picture = gtk4::Picture::for_paintable(&desktop);
            picture.set_content_fit(gtk4::ContentFit::Cover);
            layers.set_child(Some(&picture));
        }
        layers.add_overlay(&card);
        window.set_child(Some(&layers));

        let busy = Rc::new(Self { window, waking: RefCell::default(), closed: Cell::new(false) });
        busy.close_on_waking().await;
        busy.window.present();
        glib::timeout_add_local_once(LONGEST, glib::clone!(
            #[strong]
            busy,
            move || busy.close()
        ));
        busy
    }

    async fn close_on_waking(self: &Rc<Self>) {
        // The clock tells at once; logind's signal came almost 2 s later. The
        // signal is still needed for a hibernation that is broken off.
        let before = time_not_running();
        let busy = Rc::downgrade(self);
        glib::timeout_add_local(WAKE_CHECK, move || match busy.upgrade() {
            Some(busy) if time_not_running() - before < WAKE_JUMP => {
                if busy.closed.get() { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
            }
            Some(busy) => {
                busy.close();
                glib::ControlFlow::Break
            }
            None => glib::ControlFlow::Break,
        });

        let Ok(bus) = system_bus().await else { return };
        let busy = Rc::downgrade(self);
        self.waking.replace(Some(bus.subscribe_to_signal(
            Some("org.freedesktop.login1"),
            Some("org.freedesktop.login1.Manager"),
            Some("PrepareForSleep"),
            Some("/org/freedesktop/login1"),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                let going_to_sleep = signal.parameters.child_value(0).get::<bool>();
                if going_to_sleep == Some(false)
                    && let Some(busy) = busy.upgrade()
                {
                    busy.close();
                }
            },
        )));
    }

    pub fn close(&self) {
        if !self.closed.replace(true) {
            self.waking.take();
            self.window.destroy();
        }
    }
}

/// The screen as it is now, small, blurred beyond reading and darkened.
/// Drawn to the full size it is smooth.
async fn blurred_desktop() -> Option<gdk::MemoryTexture> {
    let ppm = command::output_bytes(&["grim", "-s", "0.25", "-t", "ppm", "-"]).await?;
    let mut image = Image::from_ppm(&ppm)?;
    for _ in 0..3 {
        image.blur(3); // three box blurs look like a Gaussian one
    }
    for value in &mut image.pixels {
        *value = (u16::from(*value) * 7 / 10) as u8;
    }
    Some(gdk::MemoryTexture::new(
        image.width as i32,
        image.height as i32,
        gdk::MemoryFormat::R8g8b8,
        &glib::Bytes::from_owned(image.pixels),
        image.width * 3,
    ))
}

/// RGB, 8 bits each, without padding.
struct Image {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Image {
    /// "P6 WIDTH HEIGHT 255", one whitespace character, then the pixels.
    fn from_ppm(ppm: &[u8]) -> Option<Self> {
        let mut rest = ppm;
        let mut field = || {
            let end = rest.iter().position(u8::is_ascii_whitespace)?;
            let text = std::str::from_utf8(&rest[..end]).ok()?;
            rest = &rest[end + 1..];
            Some(text)
        };
        if field()? != "P6" {
            return None;
        }
        let width: usize = field()?.parse().ok()?;
        let height: usize = field()?.parse().ok()?;
        let depth = field()?;
        let size = width.checked_mul(height)?.checked_mul(3)?;
        (depth == "255" && size > 0 && rest.len() == size)
            .then(|| Self { width, height, pixels: rest.to_vec() })
    }

    /// Replaces each pixel by the average of those up to `radius` away.
    fn blur(&mut self, radius: usize) {
        let (width, height) = (self.width, self.height);
        for row in 0..height {
            self.blur_line(row * width, 1, width, radius);
        }
        for column in 0..width {
            self.blur_line(column, width, height, radius);
        }
    }

    /// Blurs `count` pixels from `start`, each `step` after the last.
    fn blur_line(&mut self, start: usize, step: usize, count: usize, radius: usize) {
        for channel in 0..3 {
            let at = |i: usize| (start + i * step) * 3 + channel;
            let line: Vec<u32> = (0..count).map(|i| self.pixels[at(i)].into()).collect();
            for i in 0..count {
                let near = &line[i.saturating_sub(radius)..count.min(i + radius + 1)];
                self.pixels[at(i)] = (near.iter().sum::<u32>() / near.len() as u32) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_whole_images() {
        let image = Image::from_ppm(b"P6\n2 1\n255\n\n\x01\x02\x03\x04\x05").unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.pixels, [10, 1, 2, 3, 4, 5]);
        for broken in [&b""[..], b"P6\n2 1\n255\n\x01", b"P5\n1 1\n255\n\x01\x02\x03", b"P6\n0 0\n255\n"] {
            assert!(Image::from_ppm(broken).is_none());
        }
    }

    #[test]
    fn blur_spreads_a_dot_and_keeps_plain_areas() {
        let mut dot = Image { width: 3, height: 3, pixels: vec![0; 27] };
        dot.pixels[4 * 3] = 90; // red, in the middle
        dot.blur(1);
        assert_eq!(dot.pixels[4 * 3], 10);
        assert!(dot.pixels.chunks(3).all(|p| p[0] > 0 && p[1..] == [0, 0]));

        let mut plain = Image { width: 5, height: 4, pixels: vec![77; 60] };
        plain.blur(3);
        assert!(plain.pixels.iter().all(|&value| value == 77));
    }
}
