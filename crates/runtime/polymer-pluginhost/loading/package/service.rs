use super::plugin::PluginPackage;
use crate::runtime::ServicePluginInstance;
use polymer_pluginmanifest::{PluginManifest, ServiceBlock, ServiceEventName};

pub type ServicePlugin = PluginPackage<ServiceBlock>;

impl ServicePluginInstance for ServicePlugin {
    fn events(&self) -> &[ServiceEventName] {
        PluginManifest::events(self)
    }
}
