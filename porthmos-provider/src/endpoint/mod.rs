use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::Url;

use crate::{ErrorKind, Locality, ProviderError, Timeouts};

const MAX_ADDRESS_BYTES: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    Invalid,
    Scheme,
    PlainHttp,
    Credentials,
    QueryOrFragment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    text: String,
    origin: String,
    this_computer: bool,
    named_localhost: bool,
}

fn is_loopback(host: &str) -> bool {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.eq_ignore_ascii_case("localhost") || bare.parse::<IpAddr>().is_ok_and(|address| address.is_loopback())
}

impl Address {
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let text = text.trim();
        if text.len() > MAX_ADDRESS_BYTES {
            return Err(AddressError::Invalid);
        }
        let url = Url::parse(text).map_err(|_| AddressError::Invalid)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(if text.contains("://") { AddressError::Scheme } else { AddressError::Invalid });
        }
        let host = url.host_str().filter(|host| !host.is_empty()).ok_or(AddressError::Invalid)?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(AddressError::Credentials);
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(AddressError::QueryOrFragment);
        }
        let this_computer = is_loopback(host);
        if url.scheme() == "http" && !this_computer {
            return Err(AddressError::PlainHttp);
        }
        Ok(Self {
            named_localhost: host.eq_ignore_ascii_case("localhost"),
            text: url.as_str().trim_end_matches('/').to_string(),
            origin: url.origin().ascii_serialization(),
            this_computer,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn is_this_computer(&self) -> bool {
        self.this_computer
    }

    fn pinned(&self) -> Option<[SocketAddr; 2]> {
        let loopback = [IpAddr::from(Ipv4Addr::LOCALHOST), IpAddr::from(Ipv6Addr::LOCALHOST)];
        self.named_localhost.then(|| loopback.map(|address| SocketAddr::new(address, 0)))
    }

    pub fn join(&self, path: &str) -> String {
        format!("{}{path}", self.text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub address: Address,
    pub runs_here: bool,
    pub context_window: u64,
}

impl Endpoint {
    pub fn locality(&self) -> Locality {
        if self.address.is_this_computer() && self.runs_here { Locality::Local } else { Locality::Cloud }
    }
}

pub fn client_for(address: &Address, timeouts: &Timeouts) -> Result<reqwest::Client, ProviderError> {
    let builder = crate::http::builder(timeouts);
    let builder = if address.is_this_computer() { builder.no_proxy() } else { builder };
    let builder = match address.pinned() {
        Some(loopback) => builder.resolve_to_addrs("localhost", &loopback),
        None => builder,
    };
    builder.build().map_err(|_| ProviderError::new(ErrorKind::Network, None, "the HTTP client could not be set up"))
}

#[cfg(test)]
mod tests;
