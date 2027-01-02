mod definition;

use crate::{
    Error,
    installable::{ModDefinition, mods::ModHandler},
};
use definition::{Definition, Target};
use std::{collections::BTreeMap, path::Path};

pub(crate) struct Riivolution;

impl ModHandler for Riivolution {
    fn probe(&self, path: &Path) -> bool {
        path.join("riivolution")
            .read_dir()
            .is_ok_and(|mut entries| {
                entries.any(|entry| {
                    entry.is_ok_and(|entry| {
                        entry.file_type().is_ok_and(|kind| kind.is_file())
                            && entry.path().extension().is_some_and(|ext| ext == "xml")
                    })
                })
            })
    }

    fn validate(&self, manifest: &BTreeMap<String, String>) -> Result<(), Error> {
        if manifest.keys().any(|path| Self::definition(path).is_some()) {
            return Ok(());
        }
        Err(Error::Unsupported("missing Riivolution definition".into()))
    }

    fn matches(&self, title: &str, target: serde_json::Value) -> bool {
        serde_json::from_value::<Target>(target).is_ok_and(|filter| filter.matches(title))
    }

    fn prepare_file(&self, name: &str, data: &mut Vec<u8>) -> Result<Option<ModDefinition>, Error> {
        let Some(file) = Self::definition(name) else {
            return Ok(None);
        };
        *data = Self::sanitize(data)?;
        Definition::parse(name, file, data).map(Some)
    }
}

impl Riivolution {
    fn definition(path: &str) -> Option<&str> {
        path.strip_prefix("riivolution/")
            .filter(|name| !name.contains('/') && name.ends_with(".xml"))
    }

    fn sanitize(data: &[u8]) -> Result<Vec<u8>, Error> {
        use quick_xml::{Reader, Writer, events::Event};
        let invalid = |e: quick_xml::Error| Error::Unsupported(e.to_string());
        let mut reader = Reader::from_reader(data);
        let mut writer = Writer::new(Vec::new());
        let mut disc = false;
        let mut depth = 0usize;
        loop {
            let event = reader.read_event().map_err(invalid)?;
            match &event {
                Event::Eof => break,
                Event::DocType(_) => {
                    return Err(Error::Unsupported("Riivolution document type".into()));
                }
                Event::Start(e) | Event::Empty(e) if depth == 0 => {
                    if disc || e.name().as_ref() != b"wiidisc" {
                        return Err(Error::Unsupported("invalid wiidisc root".into()));
                    }
                    disc = true;
                    Self::validate_paths(e, reader.decoder())?;
                }
                Event::Start(e) if e.name().as_ref() == b"savegame" => {
                    reader.read_to_end(e.name()).map_err(invalid)?;
                    continue;
                }
                Event::Empty(e) if e.name().as_ref() == b"savegame" => continue,
                Event::Start(e) | Event::Empty(e) => {
                    Self::validate_paths(e, reader.decoder())?;
                }
                _ => {}
            }
            match &event {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
            writer
                .write_event(event)
                .map_err(|e| Error::Unsupported(e.to_string()))?;
        }
        if !disc || depth != 0 {
            return Err(Error::Unsupported("missing wiidisc".into()));
        }
        Ok(writer.into_inner())
    }

    fn validate_paths(
        e: &quick_xml::events::BytesStart<'_>,
        decoder: quick_xml::encoding::Decoder,
    ) -> Result<(), Error> {
        for attr in e.attributes() {
            let attr = attr.map_err(|e| Error::Unsupported(e.to_string()))?;
            let value = attr
                .decode_and_unescape_value(decoder)
                .map_err(|e| Error::Unsupported(e.to_string()))?;
            if matches!(attr.key.as_ref(), b"external" | b"root" | b"disc" | b"file")
                && (value.contains("..") || value.contains([':', '\\']) || value.starts_with("//"))
            {
                return Err(Error::Unsupported("unsafe Riivolution attribute".into()));
            }
        }
        Ok(())
    }
}
