use super::Package;
use polymer_library::{
    GameCatalog, GameCatalogError, IdentifiedLaunchable, ImportOrigin, Launchable,
};
use polymer_pluginhost::digest::{DigestAlgorithm, Digestible, PackageBinary};

impl Digestible for Package {
    fn digest(&self, algorithm: DigestAlgorithm) -> std::io::Result<String> {
        self.uri.digest(algorithm)
    }
}

impl Package {
    pub async fn prepare_registered(
        launchable: Launchable,
        catalog: &GameCatalog,
    ) -> Result<Self, crate::ScrapingError> {
        let id = launchable.id;
        let mut package = Self::from_launchable(catalog.resolve_variant(launchable).await?);
        let Some(manifest) = &package.manifest else {
            package.prepare_launch()?;
            return Ok(package);
        };
        let previous = manifest.revision.clone();
        let package = tokio::task::spawn_blocking(move || {
            package.prepare_launch()?;
            Ok::<_, crate::ScrapingError>(package)
        })
        .await
        .map_err(std::io::Error::other)??;
        if let Some(manifest) = &package.manifest
            && manifest.revision != previous
            && let Err(error) = catalog.refresh_manifest(id, &previous, manifest).await
        {
            tracing::warn!(%id, %error, "could not cache refreshed disc manifest");
        }
        Ok(package)
    }

    pub(super) fn rebuild_manifest(&mut self) -> Result<(), crate::ScrapingError> {
        let path = self.uri.package_path()?;
        let mut current = Self::identify(&path, Some(&self.platform), None)?;
        current.ensure_binary_identity()?;
        if current.manifest.is_none()
            || current.serial != self.serial
            || (!self.binary_digest.is_empty() && self.binary_digest != current.binary_digest)
        {
            return Err(crate::ScrapingError::InvalidMedia(format!(
                "{} no longer matches the registered disc",
                path.display()
            )));
        }
        self.binary_digest = current.binary_digest;
        self.manifest = current.manifest;
        Ok(())
    }

    /// Library identity and battery-save naming require BLAKE3. Merely identifying
    /// or exposing a package to JS does not compute it.
    pub(super) fn ensure_binary_identity(&mut self) -> Result<[u8; 32], std::io::Error> {
        if self.binary_digest.is_empty() {
            let digest =
                PackageBinary(&self.uri.package_path()?).digest(DigestAlgorithm::Blake3)?;
            if let Some(manifest) = &self.manifest {
                crate::ingest::CuePreparation::validate_files(manifest)
                    .map_err(std::io::Error::other)?;
            }
            self.binary_digest = digest;
        }
        blake3::Hash::from_hex(&self.binary_digest)
            .map(|hash| *hash.as_bytes())
            .map_err(std::io::Error::other)
    }

    pub async fn import(
        mut self,
        catalog: &GameCatalog,
        origin: ImportOrigin,
    ) -> Result<(Launchable, bool), GameCatalogError> {
        let seed = self.import.take().ok_or_else(|| {
            GameCatalogError::InvalidData(
                "a Package without import metadata cannot be imported; identify it from its path first".to_owned(),
            )
        })?;
        let (package, binary_blake3) = tokio::task::spawn_blocking(move || {
            let digest = self.ensure_binary_identity()?;
            Ok::<_, std::io::Error>((self, digest))
        })
        .await
        .map_err(|error| GameCatalogError::InvalidData(error.to_string()))?
        .map_err(|error| GameCatalogError::InvalidData(error.to_string()))?;
        Box::pin(catalog.import_package(
            IdentifiedLaunchable {
                manifest: package.manifest,
                path: package.uri,
                entrypoint: seed.entrypoint,
                package: seed.package,
                binary_blake3,
                serial: package.serial,
                title_id: package.title_id,
                disc_number: package.disc_number,
                requires_license: package.requires_license,
                parent_binary_id: seed.parent_binary_id,
                platform: package.platform,
            },
            vec![
                ("host:gumshoe".to_owned(), seed.gumshoe),
                ("host:shiratsu".to_owned(), seed.filename),
                // Clear legacy eager hashes when reimporting an existing game.
                ("host:raw-file".to_owned(), Vec::new()),
            ],
            origin,
        ))
        .await
    }
}
