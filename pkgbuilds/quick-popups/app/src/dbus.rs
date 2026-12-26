//! Small helpers for properties and calls on the system bus.

use std::borrow::Cow;
use std::collections::HashMap;

use gtk4::prelude::*;
use gtk4::{gio, glib};

const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const TIMEOUT_MS: i32 = 5000;

pub async fn system_bus() -> Result<gio::DBusConnection, glib::Error> {
    gio::bus_get_future(gio::BusType::System).await
}

/// One interface of one object on the system bus.
#[derive(Clone)]
pub struct Object {
    pub service: &'static str,
    pub path: Cow<'static, str>,
    pub interface: &'static str,
}

impl Object {
    async fn call(
        &self,
        interface: &str,
        method: &str,
        args: Option<glib::Variant>,
        timeout_ms: i32,
    ) -> Result<glib::Variant, glib::Error> {
        system_bus()
            .await?
            .call_future(
                Some(self.service),
                &self.path,
                interface,
                method,
                args.as_ref(),
                None,
                gio::DBusCallFlags::NONE,
                timeout_ms,
            )
            .await
    }

    /// Calls a method; `args` is a tuple.
    pub async fn method(
        &self,
        name: &str,
        args: glib::Variant,
    ) -> Result<glib::Variant, glib::Error> {
        self.call(self.interface, name, Some(args), TIMEOUT_MS).await
    }

    /// Calls a method without arguments that may take a while.
    pub async fn slow_method(&self, name: &str, timeout_ms: i32) -> Result<(), glib::Error> {
        self.call(self.interface, name, None, timeout_ms).await.map(drop)
    }

    /// All properties at once.
    pub async fn properties(&self) -> Result<Properties, glib::Error> {
        let args = (self.interface,).to_variant();
        let reply = self.call(PROPERTIES, "GetAll", Some(args), TIMEOUT_MS).await?;
        Ok(Properties::from_dict(&reply.child_value(0)))
    }

    pub async fn set_property(
        &self,
        name: &str,
        value: impl ToVariant,
    ) -> Result<(), glib::Error> {
        let args = (self.interface, name, value.to_variant()).to_variant();
        self.call(PROPERTIES, "Set", Some(args), TIMEOUT_MS).await.map(drop)
    }
}

pub struct Properties(HashMap<String, glib::Variant>);

impl Properties {
    fn from_dict(dict: &glib::Variant) -> Self {
        let entry = |entry: glib::Variant| {
            Some((entry.child_value(0).get()?, entry.child_value(1).as_variant()?))
        };
        Self(dict.iter().filter_map(entry).collect())
    }

    /// None if the property is absent or has another type.
    pub fn get<T: FromVariant>(&self, name: &str) -> Option<T> {
        self.0.get(name)?.get()
    }
}

/// An object's path, and its interfaces with their properties.
pub type ManagedObject = (String, HashMap<String, Properties>);

/// Every object of a service that has an ObjectManager at `path`.
pub async fn managed_objects(
    service: &'static str,
    path: &'static str,
) -> Result<Vec<ManagedObject>, glib::Error> {
    let manager = Object {
        service,
        path: path.into(),
        interface: "org.freedesktop.DBus.ObjectManager",
    };
    let reply = manager.method("GetManagedObjects", ().to_variant()).await?;
    let interface = |entry: glib::Variant| {
        let properties = Properties::from_dict(&entry.child_value(1));
        Some((entry.child_value(0).get()?, properties))
    };
    let object = |entry: glib::Variant| {
        let interfaces = entry.child_value(1).iter().filter_map(interface).collect();
        Some((entry.child_value(0).get()?, interfaces))
    };
    Ok(reply.child_value(0).iter().filter_map(object).collect())
}

/// The readable end of a D-Bus error ("GDBus.Error:some.Name: The reason").
pub fn reason(err: &glib::Error) -> String {
    let message = err.message();
    match message.rsplit(':').next().map(str::trim) {
        Some(reason) if !reason.is_empty() => reason.to_owned(),
        _ => message.to_owned(),
    }
}
