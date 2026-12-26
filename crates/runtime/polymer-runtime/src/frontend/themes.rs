/// Opens the theme picker over the shell window of `window`, slot 0 being the
/// main window. Resolves with the chosen theme's plugin ID once the shell is
/// ready to reload into it, or `None` when the picker was dismissed.
#[derive(actix::Message)]
#[rtype(result = "Result<Option<String>, String>")]
pub struct PickTheme {
    pub window: u8,
}

/// Opens the plugin manager over the shell window of `window`, slot 0 being the main window.
/// Resolves once it is dismissed.
#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct ManagePlugins {
    pub owner: String,
    pub window: u8,
    pub packages: polymer_pluginhost::packages::PackageManager,
}

/// Restyles the host-drawn prompts and loading card until the shell reloads.
#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct SetOverlayStyle(pub polymer_deno::polymer::overlay::OverlayStyle);

/// Minimizes, maximizes or closes the shell window for a theme that draws its own title bar.
#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct ControlWindow(pub polymer_deno::polymer::overlay::WindowControl);
