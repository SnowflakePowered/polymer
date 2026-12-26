use std::{collections::BTreeMap, io::Write};

use quick_xml::{
    Writer,
    events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event},
};
use serde::Serialize;

use crate::error::Error;

use super::{EmitResult, EmittedValue, Emitter, ScalarValue, SectionRef};

/// Android app preferences. Nested targets name each key by their slash-joined
/// path below the document root; booleans and unstyled numbers keep their type
/// and every other value is a string.
#[derive(Default)]
pub struct PreferencesEmitter {
    encoding: PreferencesEncoding,
    values: BTreeMap<String, Preference>,
    sections: Vec<Box<str>>,
}

/// The library whose file the preferences are written as.
#[derive(Clone, Copy, Default)]
pub enum PreferencesEncoding {
    /// The framework's `SharedPreferences` XML.
    #[default]
    Shared,
    /// The Protocol Buffers message of Jetpack's Preferences DataStore.
    DataStore,
    /// The JSON `prefs.data` file of Harmony.
    Harmony,
}

#[derive(Serialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
enum Preference {
    Boolean(bool),
    #[serde(rename = "int")]
    Integer(i64),
    Float(f64),
    String(String),
}

impl Preference {
    fn write_message(&self, message: &mut Vec<u8>) {
        match self {
            Self::Boolean(value) => message.extend([0x08, u8::from(*value)]),
            Self::Integer(value) => {
                message.push(0x18);
                PreferencesEmitter::write_varint(*value as u64, message);
            }
            Self::Float(value) => {
                message.push(0x15);
                message.extend((*value as f32).to_le_bytes());
            }
            Self::String(value) => PreferencesEmitter::write_field(0x2a, value.as_bytes(), message),
        }
    }
}

#[derive(Serialize)]
struct HarmonyEntry<'a> {
    key: &'a str,
    #[serde(flatten)]
    preference: &'a Preference,
}

impl PreferencesEmitter {
    pub fn new(encoding: PreferencesEncoding) -> Self {
        Self {
            encoding,
            ..Self::default()
        }
    }

    fn write_varint(mut value: u64, message: &mut Vec<u8>) {
        while value >= 0x80 {
            message.push(value as u8 | 0x80);
            value >>= 7;
        }
        message.push(value as u8);
    }

    fn write_field(tag: u8, bytes: &[u8], message: &mut Vec<u8>) {
        message.push(tag);
        Self::write_varint(bytes.len() as u64, message);
        message.extend(bytes);
    }

    fn data_store(&self) -> Vec<u8> {
        let mut document = Vec::new();
        for (name, preference) in &self.values {
            let mut value = Vec::new();
            preference.write_message(&mut value);
            let mut entry = Vec::new();
            Self::write_field(0x0a, name.as_bytes(), &mut entry);
            Self::write_field(0x12, &value, &mut entry);
            Self::write_field(0x0a, &entry, &mut document);
        }
        document
    }

    fn harmony(&self) -> EmitResult<Vec<u8>> {
        let data = self
            .values
            .iter()
            .map(|(key, preference)| HarmonyEntry { key, preference })
            .collect::<Vec<_>>();
        serde_json::to_vec(&serde_json::json!({ "data": data }))
            .map_err(|error| Error::emitter_message(error.to_string()))
    }

    fn shared(&self) -> EmitResult<Vec<u8>> {
        let mut document = Writer::new_with_indent(Vec::new(), b' ', 4);
        document.write_event(Event::Decl(BytesDecl::new(
            "1.0",
            Some("utf-8"),
            Some("yes"),
        )))?;
        document.write_event(Event::Start(BytesStart::new("map")))?;
        for (name, preference) in &self.values {
            let (tag, value) = match preference {
                Preference::Boolean(value) => ("boolean", value.to_string()),
                Preference::Integer(value) => ("int", value.to_string()),
                Preference::Float(value) => ("float", value.to_string()),
                Preference::String(value) => {
                    document
                        .create_element("string")
                        .with_attribute(("name", name.as_str()))
                        .write_text_content(BytesText::new(value))?;
                    continue;
                }
            };
            document.write_event(Event::Empty(
                BytesStart::new(tag)
                    .with_attributes([("name", name.as_str()), ("value", value.as_str())]),
            ))?;
        }
        document.write_event(Event::End(BytesEnd::new("map")))?;
        Ok(document.into_inner())
    }
}

impl Emitter for PreferencesEmitter {
    fn enter_section(&mut self, section: SectionRef<'_>) -> EmitResult<()> {
        section.reject_attributes("preferences")?;
        if section.repeated {
            return Err(Error::emitter_message(format!(
                "preferences cannot repeat section `{}`",
                section.path
            )));
        }
        self.sections.push(section.name.into());
        Ok(())
    }

    fn write_value(&mut self, value: EmittedValue<'_>) -> EmitResult<()> {
        let preference = match value.value {
            ScalarValue::Boolean { value, .. } => Preference::Boolean(value),
            ScalarValue::Integer { value, style: None } => Preference::Integer(value),
            ScalarValue::Float { value, style: None } => Preference::Float(value),
            scalar => Preference::String(scalar.render()?.into_owned()),
        };
        let key = self
            .sections
            .iter()
            .map(AsRef::as_ref)
            .chain([value.key])
            .collect::<Vec<_>>()
            .join("/");
        self.values.insert(key, preference);
        Ok(())
    }

    fn exit_section(&mut self, section: SectionRef<'_>) -> EmitResult<()> {
        let entered = self.sections.pop().ok_or_else(|| {
            Error::emitter_message("exited a preferences section that was never entered")
        })?;
        if entered.as_ref() != section.name {
            return Err(Error::emitter_message(format!(
                "exited preferences section `{}` while `{entered}` was active",
                section.name
            )));
        }
        Ok(())
    }

    fn finish(&mut self, writer: &mut dyn Write) -> EmitResult<()> {
        writer.write_all(&match self.encoding {
            PreferencesEncoding::Shared => self.shared()?,
            PreferencesEncoding::DataStore => self.data_store(),
            PreferencesEncoding::Harmony => self.harmony()?,
        })?;
        Ok(())
    }
}
