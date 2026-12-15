use super::descriptor::{Cue, Descriptor, Gdi};
use crate::ScrapingError;
use polymer_library::{CuePart, CueTemplate, PackageManifest};
use std::path::Path;

pub(crate) struct CuePreparation;

impl CuePreparation {
    pub(crate) fn finalize(manifest: &mut PackageManifest) -> Result<(), ScrapingError> {
        Self::validate_files(manifest)?;
        match Self::is_gdi(manifest) {
            true => Self::template::<Gdi>(manifest),
            false => Self::template::<Cue>(manifest),
        }
    }

    pub(crate) fn entrypoint(manifest: &PackageManifest) -> &'static str {
        match Self::is_gdi(manifest) {
            true => Gdi::ENTRYPOINT,
            false => Cue::ENTRYPOINT,
        }
    }

    fn is_gdi(manifest: &PackageManifest) -> bool {
        Path::new(&manifest.descriptor.name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gdi"))
    }

    fn template<D: Descriptor>(manifest: &mut PackageManifest) -> Result<(), ScrapingError> {
        let expected = D::operands(manifest)?;
        let mut parts = Vec::new();
        let mut count = 0;
        for line in manifest.cue.split_inclusive('\n') {
            let Some((start, end)) = D::operand(line)? else {
                parts.push(CuePart::Text(line.to_owned()));
                continue;
            };
            let name = line[start..end].trim_matches('"');
            let index = manifest
                .files
                .iter()
                .position(|file| file.name.replace('\\', "/") == name.replace('\\', "/"))
                .ok_or_else(|| {
                    ScrapingError::InvalidMedia(format!("unbound CUE operand: {name}"))
                })?;
            parts.push(CuePart::Text(line[..start].to_owned()));
            parts.push(CuePart::File(index));
            parts.push(CuePart::Text(line[end..].to_owned()));
            count += 1;
        }
        if count != expected {
            return Err(ScrapingError::InvalidMedia(
                "CUE operand count differs from parsed descriptor".into(),
            ));
        }
        manifest.template = Some(CueTemplate { parts });
        manifest.error = None;
        Ok(())
    }
}
