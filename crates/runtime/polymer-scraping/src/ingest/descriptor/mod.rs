mod cue;
mod gdi;

use crate::ScrapingError;
pub(crate) use cue::Cue;
pub(crate) use gdi::Gdi;
use polymer_library::PackageManifest;

/// A disc descriptor format whose file operands are rebound to launch-bundle names.
pub(crate) trait Descriptor {
    const ENTRYPOINT: &'static str;

    /// The number of operands the descriptor declares.
    fn operands(manifest: &PackageManifest) -> Result<usize, ScrapingError>;

    /// The byte range of the file operand on a descriptor line, if it has one.
    fn operand(line: &str) -> Result<Option<(usize, usize)>, ScrapingError>;
}
