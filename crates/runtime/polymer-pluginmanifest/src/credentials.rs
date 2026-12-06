use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use url::Url;

use crate::{PackageError, PackageSource};

/// A `[[credentials]]` entry: an external account the user logs in to through the host's
/// login window.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialDeclaration {
    pub id: String,
    pub display: String,
    pub login: Url,
    pub origins: Vec<String>,
    pub fields: BTreeMap<String, String>,
    #[serde(default)]
    pub success: Option<String>,
    #[serde(default, rename = "stylesheet")]
    stylesheet_path: Option<PathBuf>,
    #[serde(skip)]
    stylesheet: Option<String>,
}

/// The `[plugin.credentials]` table: the credentials a plugin reads.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialUses {
    #[serde(default)]
    pub uses: Vec<String>,
}

impl CredentialDeclaration {
    /// The stylesheet applied to pages on the credential's origins.
    pub fn stylesheet(&self) -> Option<&str> {
        self.stylesheet.as_deref()
    }

    /// Whether `url` is on one of the credential's origins.
    pub fn allows(&self, url: &Url) -> bool {
        let origin = url.origin().ascii_serialization();
        self.origins.contains(&origin)
    }

    pub(crate) fn prepare_all(
        declarations: &mut [Self],
        source: &PackageSource,
    ) -> Result<(), PackageError> {
        let mut ids = BTreeSet::new();
        for declaration in declarations.iter_mut() {
            if !ids.insert(declaration.id.clone()) {
                return Err(PackageError::DuplicateCredential(declaration.id.clone()));
            }
            declaration.prepare(source)?;
        }
        Ok(())
    }

    fn prepare(&mut self, source: &PackageSource) -> Result<(), PackageError> {
        let invalid = |reason: &str| PackageError::InvalidCredential {
            id: self.id.clone(),
            reason: reason.to_owned(),
        };
        if !crate::PluginId::is_valid_name(&self.id) {
            return Err(invalid(
                "the ID must be lowercase letters, digits, '-' or '_'",
            ));
        }
        if self.display.trim().is_empty() {
            return Err(invalid("display must not be empty"));
        }
        if self.fields.is_empty() || self.fields.values().any(String::is_empty) {
            return Err(invalid("fields must name at least one form field"));
        }
        let origins_valid = !self.origins.is_empty()
            && self.origins.iter().all(|origin| {
                Url::parse(origin).is_ok_and(|url| {
                    url.scheme() == "https" && url.origin().ascii_serialization() == *origin
                })
            });
        if !origins_valid {
            return Err(invalid(
                "origins must be HTTPS origins such as https://example.org",
            ));
        }
        if !self.allows(&self.login) {
            return Err(invalid("the login page must be on one of the origins"));
        }
        if let Some(path) = &self.stylesheet_path {
            let relative = PackageSource::relative(path)
                .map_err(|_| invalid("stylesheet must be a package-relative path"))?;
            let css = source.read_to_string(&relative)?;
            if css.to_ascii_lowercase().contains("url(") {
                return Err(invalid("stylesheets must not contain url("));
            }
            self.stylesheet = Some(css);
        }
        Ok(())
    }
}
