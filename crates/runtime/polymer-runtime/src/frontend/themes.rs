/// Opens the theme picker. Resolves with the chosen theme's plugin ID once the
/// shell is ready to reload into it, or `None` when the picker was dismissed.
#[derive(actix::Message)]
#[rtype(result = "Result<Option<String>, String>")]
pub struct PickTheme;
