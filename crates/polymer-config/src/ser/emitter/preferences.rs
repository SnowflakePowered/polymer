use std::{collections::BTreeMap, io::Write};

use quick_xml::{
    Writer,
    events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event},
};

use crate::error::Error;

use super::{EmitResult, EmittedValue, Emitter, ScalarValue, SectionRef};

/// An Android `SharedPreferences` file. Nested targets name each key by their
/// slash-joined path below the document root; booleans keep their type and
/// every other value is a string.
#[derive(Default)]
pub struct PreferencesEmitter {
    values: BTreeMap<String, Preference>,
    sections: Vec<Box<str>>,
}

enum Preference {
    Boolean(bool),
    String(String),
}

impl PreferencesEmitter {
    pub fn new() -> Self {
        Self::default()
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
        let mut document = Writer::new_with_indent(Vec::new(), b' ', 4);
        document.write_event(Event::Decl(BytesDecl::new(
            "1.0",
            Some("utf-8"),
            Some("yes"),
        )))?;
        document.write_event(Event::Start(BytesStart::new("map")))?;
        for (name, preference) in &self.values {
            match preference {
                Preference::Boolean(value) => {
                    let value = value.to_string();
                    document.write_event(Event::Empty(
                        BytesStart::new("boolean")
                            .with_attributes([("name", name.as_str()), ("value", value.as_str())]),
                    ))?;
                }
                Preference::String(value) => {
                    document
                        .create_element("string")
                        .with_attribute(("name", name.as_str()))
                        .write_text_content(BytesText::new(value))?;
                }
            }
        }
        document.write_event(Event::End(BytesEnd::new("map")))?;
        writer.write_all(document.get_ref())?;
        Ok(())
    }
}
