//! The bar's pop-ups in one resident program.
//!
//! The bar icons call `Toggle` with a pop-up's name:
//!
//! ```text
//! busctl --user call org.surfacearch.Popups /org/surfacearch/Popups \
//!     org.surfacearch.Popups Toggle s sound|wifi|bluetooth|battery|calendar|power|updates
//! ```
//!
//! Toggle opens that pop-up (closing any other), or closes it if it is open.
//! `--bus-name NAME` takes another name on the bus, to run a trial version
//! next to the installed one; path and interface stay the same.
//!
//! `quick-popups wifi-cleanup` instead forgets Wi-Fi networks unused for 30
//! days, except kept ones (wifi-cleanup.timer), and exits.

mod battery;
mod bluetooth;
mod busy;
mod calendar;
mod command;
mod dbus;
mod iwd;
mod popup;
mod power;
mod sound;
mod updates;
mod wifi;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use gtk4::{gio, glib};

use popup::Popup;

const BUS_NAME: &str = "org.surfacearch.Popups";
const OBJECT_PATH: &str = "/org/surfacearch/Popups";
const INTERFACE_XML: &str = r#"<node><interface name="org.surfacearch.Popups">
  <method name="Toggle"><arg type="s" name="popup" direction="in"/></method>
</interface></node>"#;

/// The pop-up on screen, if any.
#[derive(Default)]
struct Service {
    open: RefCell<Option<(String, Rc<Popup>)>>,
}

impl Service {
    fn toggle(self: &Rc<Self>, name: &str) {
        // taken out first: closing calls back into `open`
        let current = self.open.take();
        if let Some((current_name, popup)) = current {
            popup.close();
            if current_name == name {
                return;
            }
        }
        let popup = match name {
            "battery" => battery::open(),
            "bluetooth" => bluetooth::open(),
            "calendar" => calendar::open(),
            "power" => power::open(),
            "sound" => sound::open(),
            "updates" => updates::open(),
            "wifi" => wifi::open(),
            _ => {
                eprintln!("unknown pop-up {name:?}");
                return;
            }
        };
        let service = Rc::downgrade(self);
        popup.connect_closed(move || {
            if let Some(service) = service.upgrade() {
                service.open.take();
            }
        });
        self.open.replace(Some((name.to_owned(), popup)));
    }
}

enum Mode {
    Service { bus_name: String },
    WifiCleanup,
}

fn parse_args() -> Option<Mode> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => Some(Mode::Service { bus_name: BUS_NAME.to_owned() }),
        ["--bus-name", name] if gio::dbus_is_name(name) => {
            Some(Mode::Service { bus_name: name.to_owned() })
        }
        ["wifi-cleanup"] => Some(Mode::WifiCleanup),
        _ => None,
    }
}

fn main() -> ExitCode {
    match parse_args() {
        Some(Mode::Service { bus_name }) => serve(&bus_name),
        Some(Mode::WifiCleanup) => {
            match glib::MainContext::default().block_on(iwd::cleanup()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("Wi-Fi cleanup failed: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        None => {
            eprintln!("usage: quick-popups [--bus-name NAME | wifi-cleanup]");
            ExitCode::from(2)
        }
    }
}

fn serve(bus_name: &str) -> ExitCode {
    // Small windows without animations: drawing on the CPU opens the first
    // pop-up in ~0.1 s instead of ~1 s, and takes half the memory.
    if std::env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: nothing has started another thread yet
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    if let Err(err) = gtk4::init() {
        eprintln!("can't start GTK: {err}");
        return ExitCode::FAILURE;
    }
    popup::load_css();

    let interface = gio::DBusNodeInfo::for_xml(INTERFACE_XML)
        .ok()
        .and_then(|node| node.lookup_interface(BUS_NAME))
        .expect("the interface XML is valid");
    let service = Rc::new(Service::default());
    let main_loop = glib::MainLoop::new(None, false);

    // Registered as soon as the bus connects, before the name is taken, so
    // the call that started us (D-Bus activation) finds the object.
    let on_bus = move |connection: gio::DBusConnection, _name: &str| {
        let service = service.clone();
        let registered = connection
            .register_object(OBJECT_PATH, &interface)
            .method_call(move |_, _, _, _, _method, params, invocation| {
                // GDBus checks method and argument types against the XML
                let name = params.child_value(0).str().unwrap_or_default().to_owned();
                invocation.return_value(None); // answer first: the caller needn't wait
                let service = service.clone();
                glib::idle_add_local_once(move || service.toggle(&name));
            })
            .build();
        if let Err(err) = registered {
            eprintln!("can't register {OBJECT_PATH}: {err}");
        }
    };
    let lost = Rc::new(std::cell::Cell::new(false));
    let on_lost = glib::clone!(
        #[strong]
        main_loop,
        #[strong]
        lost,
        move |_: Option<gio::DBusConnection>, name: &str| {
            eprintln!("{name} is taken (already running?), or there is no session bus");
            lost.set(true);
            main_loop.quit();
        }
    );
    let _owner = gio::bus_own_name(
        gio::BusType::Session,
        bus_name,
        gio::BusNameOwnerFlags::NONE,
        on_bus,
        |_, _| {},
        on_lost,
    );
    main_loop.run();
    if lost.get() { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
