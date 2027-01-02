use crate::installable::ModDefinition;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Definition {
    #[serde(rename = "@version")]
    version: u32,
    id: Target,
    options: Options,
}
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub(super) struct Target {
    #[serde(rename = "@game")]
    game: String,
    #[serde(rename = "@developer")]
    developer: Option<String>,
    region: Vec<Region>,
}

#[derive(Deserialize, Serialize)]
struct Region {
    #[serde(rename = "@type")]
    code: String,
}

impl Target {
    pub(super) fn matches(&self, title: &str) -> bool {
        title.len() == 6
            && title.is_ascii()
            && title.starts_with(&self.game)
            && self
                .developer
                .as_deref()
                .is_none_or(|dev| dev == &title[4..])
            && (self.region.is_empty()
                || self.region.iter().any(|region| region.code == title[3..4]))
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Options {
    section: Vec<Section>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Section {
    #[serde(rename = "@name")]
    name: String,
    option: Vec<Setting>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Setting {
    #[serde(rename = "@name")]
    name: String,
    #[serde(rename = "@id")]
    id: String,
    #[serde(rename = "@default")]
    default: usize,
    choice: Vec<Choice>,
}
#[derive(Deserialize)]
struct Choice {
    #[serde(rename = "@name")]
    name: String,
}

impl Definition {
    pub(super) fn parse(
        path: &str,
        xml: &str,
        bytes: &[u8],
    ) -> Result<ModDefinition, crate::Error> {
        let definition: Self = quick_xml::de::from_reader(bytes)
            .map_err(|e| crate::Error::Unsupported(e.to_string()))?;
        if definition.version != 1 {
            return Err(crate::Error::Unsupported(
                "unsupported wiidisc version".into(),
            ));
        }
        let mut settings = Vec::new();
        for section in definition.options.section {
            for setting in section.option {
                if setting.default > setting.choice.len() {
                    return Err(crate::Error::Unsupported(
                        "invalid Riivolution default".into(),
                    ));
                }
                let choices = setting
                    .choice
                    .into_iter()
                    .map(|c| c.name)
                    .collect::<Vec<_>>();
                settings.push(json!({"xml":xml,"section-name":section.name,"option-name":setting.name,"option-id":setting.id,"choice":setting.default,"choices":choices}));
            }
        }
        Ok(ModDefinition {
            path: path.to_owned(),
            target: json!(definition.id),
            settings,
        })
    }
}
