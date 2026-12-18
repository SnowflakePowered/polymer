use std::{ffi::OsString, io, path::Path};

/// A temporary loader manifest that enables Polymer's swapchain layer. The
/// loader reads it whenever the guest creates an instance, so it lives as
/// long as the guest.
pub struct VulkanLayer(tempfile::TempDir);

impl VulkanLayer {
    pub const NAME: &str = "VK_LAYER_POLYMER_swapchain";

    pub fn install(library: &Path) -> io::Result<Self> {
        if !library.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Vulkan hook is missing at {}", library.display()),
            ));
        }
        let directory = tempfile::Builder::new()
            .prefix("polymer-vulkan-layer-")
            .tempdir()?;
        let manifest = serde_json::json!({
            "file_format_version": "1.2.0",
            "layer": {
                "name": Self::NAME,
                "type": "GLOBAL",
                "library_path": library,
                "api_version": "1.4.0",
                "implementation_version": "1",
                "description": "Polymer Vulkan swapchain layer",
                "functions": {
                    "vkNegotiateLoaderLayerInterfaceVersion":
                        "vkNegotiateLoaderLayerInterfaceVersion"
                },
                "enable_environment": {
                    "POLYMER_VULKAN_LAYER": "1"
                },
                "disable_environment": {
                    "DISABLE_POLYMER_VULKAN_LAYER": "1"
                }
            }
        });
        let file = std::fs::File::create(directory.path().join("polymer-layer.json"))?;
        serde_json::to_writer_pretty(file, &manifest).map_err(io::Error::other)?;
        Ok(Self(directory))
    }

    pub fn environment(&self) -> [(OsString, OsString); 2] {
        [
            ("VK_LAYER_PATH".into(), self.0.path().as_os_str().to_owned()),
            ("VK_INSTANCE_LAYERS".into(), Self::NAME.into()),
        ]
    }
}
