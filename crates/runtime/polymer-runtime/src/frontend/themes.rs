/// Opens the theme picker. Resolves with the chosen theme's plugin ID once the
/// shell is ready to reload into it, or `None` when the picker was dismissed.
#[derive(actix::Message)]
#[rtype(result = "Result<Option<String>, String>")]
pub struct PickTheme;

/// Restyles the host-drawn prompts and loading card until the shell reloads.
#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct SetOverlayStyle(pub polymer_deno::polymer::overlay::OverlayStyle);

/// Minimizes, maximizes or closes the shell window for a theme that draws its own title bar.
#[derive(actix::Message)]
#[rtype(result = "Result<(), String>")]
pub struct ControlWindow(pub polymer_deno::polymer::overlay::WindowControl);
