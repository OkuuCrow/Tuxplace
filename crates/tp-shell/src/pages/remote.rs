//! Calling services on the system bus without a typed client for each one.

use serde::de::DeserializeOwned;
use serde::Serialize;
use tp_ui::bus::{message, system, Answer};
use zbus::blocking::proxy::Builder;
use zbus::blocking::Proxy;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{DynamicType, OwnedValue, Type, Value};

/// One object of a service.
#[derive(Clone, Debug)]
pub struct Remote {
    service: &'static str,
    path: String,
    interface: &'static str,
}

impl Remote {
    pub fn new(service: &'static str, path: &str, interface: &'static str) -> Self {
        Self {
            service,
            path: path.to_owned(),
            interface,
        }
    }

    fn proxy(&self) -> Answer<Proxy<'static>> {
        Builder::<Proxy<'static>>::new(system()?)
            .destination(self.service)
            .and_then(|builder| builder.path(self.path.clone()))
            .and_then(|builder| builder.interface(self.interface))
            // Each of these only lives for a moment, so remembering values makes no sense.
            .map(|builder| builder.cache_properties(CacheProperties::No))
            .and_then(Builder::build)
            .map_err(message)
    }

    pub fn call<B, R>(&self, method: &str, body: &B) -> Answer<R>
    where
        B: Serialize + DynamicType,
        R: DeserializeOwned + Type,
    {
        let reply = self.proxy()?.call_method(method, body).map_err(message)?;
        let body = reply.body();
        body.deserialize().map_err(message)
    }

    pub fn get<T>(&self, property: &str) -> Answer<T>
    where
        T: TryFrom<OwnedValue>,
        T::Error: Into<zbus::Error>,
    {
        self.proxy()?.get_property(property).map_err(message)
    }

    pub fn set<'v>(&self, property: &str, value: impl Into<Value<'v>>) -> Answer<()> {
        self.proxy()?
            .set_property(property, value.into())
            .map_err(|error| message(error.into()))
    }
}
