// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reading the two binaries' settings: the shared functions of [`zkv_net::settings`] with what the relay
//! and the gateway have in common.

use zkv_config::Config;
use zkv_net::client::Client;
pub use zkv_net::settings::{
    admin_key, is_dev, listen_addr, message as config_message, now, number, signing_key,
};
use zkv_net::{Resumption, ServeOptions};

use crate::UPSTREAM_TIMEOUT;

/// TLS if a certificate is configured (required off loopback, [`zkv_net::bind`]), never resuming
/// sessions (a ticket would link two requests of one device) and one request per connection.
pub fn serve_options(
    config: &Config,
    cert_key: &str,
    key_key: &str,
) -> Result<ServeOptions, String> {
    zkv_net::settings::serve_options(config, cert_key, key_key, Resumption::Disabled, false)
}

/// A client for the upstream at `url_key`, waiting at most [`UPSTREAM_TIMEOUT`].
pub fn upstream(
    config: &Config,
    url_key: &str,
    ca_key: &str,
    max_body: usize,
) -> Result<Client, String> {
    zkv_net::settings::upstream(config, url_key, ca_key, UPSTREAM_TIMEOUT, max_body)
}
