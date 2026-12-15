use super::Descriptor;
use crate::ScrapingError;
use polymer_library::PackageManifest;

pub(crate) struct Gdi;

impl Descriptor for Gdi {
    const ENTRYPOINT: &'static str = "disc.gdi";

    fn operands(manifest: &PackageManifest) -> Result<usize, ScrapingError> {
        manifest
            .cue
            .trim_start_matches('\u{feff}')
            .split_whitespace()
            .next()
            .and_then(|count| count.parse().ok())
            .ok_or_else(|| ScrapingError::InvalidMedia("GDI is missing its track count".into()))
    }

    /// A track line names its file after the track number, start, type, and sector size.
    fn operand(line: &str) -> Result<Option<(usize, usize)>, ScrapingError> {
        let mut rest = line.trim_start_matches('\u{feff}').trim_start();
        for _ in 0..4 {
            let Some(end) = rest.find(char::is_whitespace) else {
                return Ok(None);
            };
            if !rest[..end].bytes().all(|byte| byte.is_ascii_digit()) {
                return Ok(None);
            }
            rest = rest[end..].trim_start();
        }
        let start = line.len() - rest.len();
        let len = match rest.strip_prefix('"') {
            Some(quoted) => quoted.find('"').map(|end| end + 2),
            None => Some(rest.find(char::is_whitespace).unwrap_or(rest.len())),
        };
        let len = len
            .filter(|len| *len > 0)
            .ok_or_else(|| ScrapingError::InvalidMedia("invalid GDI file operand".into()))?;
        Ok(Some((start, start + len)))
    }
}
