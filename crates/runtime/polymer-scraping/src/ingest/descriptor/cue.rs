use super::Descriptor;
use crate::ScrapingError;
use polymer_library::PackageManifest;

pub(crate) struct Cue;

impl Descriptor for Cue {
    const ENTRYPOINT: &'static str = "disc.cue";

    fn operands(manifest: &PackageManifest) -> Result<usize, ScrapingError> {
        let sheet = manifest.cue_sheet().map_err(ScrapingError::InvalidMedia)?;
        Ok(sheet.files.len() + usize::from(sheet.header.cdtextfile.is_some()))
    }

    /// cuna validates syntax; retain all original text except FILE/CDTEXTFILE operands.
    fn operand(line: &str) -> Result<Option<(usize, usize)>, ScrapingError> {
        let text = line.trim_start_matches('\u{feff}').trim_start();
        let command_end = text.find(char::is_whitespace).unwrap_or(text.len());
        let command = &text[..command_end];
        if !command.eq_ignore_ascii_case("FILE") && !command.eq_ignore_ascii_case("CDTEXTFILE") {
            return Ok(None);
        }
        let operand = text[command_end..].trim_start();
        let start = line.len() - operand.len();
        let len = if command.eq_ignore_ascii_case("CDTEXTFILE") {
            Some(operand.trim_end().len())
        } else if let Some(quoted) = operand.strip_prefix('"') {
            quoted.find('"').map(|end| end + 2)
        } else {
            Some(operand.find(char::is_whitespace).unwrap_or(operand.len()))
        };
        let len = len
            .filter(|len| *len > 0)
            .ok_or_else(|| ScrapingError::InvalidMedia("invalid CUE file operand".into()))?;
        Ok(Some((start, start + len)))
    }
}
