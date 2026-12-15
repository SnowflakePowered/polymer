use serde::Deserialize;
use url::Url;

use crate::PackageError;

/// A `[plugin.secrets.<id>]` table: a secret the plugin receives from a keyserver, and the hosts
/// requests carrying it may go to.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretDeclaration {
    pub keyserver: Url,
    pub fields: Vec<String>,
    pub hosts: Vec<String>,
}

impl SecretDeclaration {
    pub(crate) fn validate(
        &self,
        id: &str,
        allowed_hosts: &[String],
        insecure_hosts: &[String],
    ) -> Result<(), PackageError> {
        let invalid = |reason: String| PackageError::InvalidSecret {
            id: id.to_owned(),
            reason,
        };
        let name = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        };
        if !name(id) || !self.fields.iter().all(|field| name(field)) || self.fields.is_empty() {
            return Err(invalid(
                "the ID and fields must be nonempty letters, digits, '-' or '_'".to_owned(),
            ));
        }
        let loopback = self
            .keyserver
            .host_str()
            .is_some_and(|host| matches!(host, "localhost" | "127.0.0.1" | "[::1]"));
        if self.keyserver.scheme() != "https" && !(self.keyserver.scheme() == "http" && loopback) {
            return Err(invalid(format!(
                "keyserver {} must use https",
                self.keyserver
            )));
        }
        if self.hosts.is_empty() {
            return Err(invalid("hosts must not be empty".to_owned()));
        }
        match self
            .hosts
            .iter()
            .find(|host| !allowed_hosts.contains(host) || insecure_hosts.contains(host))
        {
            Some(host) => Err(invalid(format!(
                "host '{host}' must be in allowed-hosts and not in insecure-hosts"
            ))),
            None => Ok(()),
        }
    }
}
