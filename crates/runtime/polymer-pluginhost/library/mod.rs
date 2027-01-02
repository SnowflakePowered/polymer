use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use polymer_deno::polymer::library::{GamesGet, GamesList, LaunchablesGet, Library, LibraryError};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};

/// Read access to the game library, when the host has one.
#[derive(Clone, Default)]
pub(crate) struct LibraryBinding(pub(crate) Option<Library>);

impl LibraryBinding {
    fn library(state: &Rc<RefCell<OpState>>) -> Result<Library, JsErrorBox> {
        state
            .borrow()
            .borrow::<Self>()
            .0
            .clone()
            .ok_or_else(|| JsErrorBox::generic("the library is unavailable"))
    }

    async fn call<M>(recipient: actix::Recipient<M>, message: M) -> Result<Value, JsErrorBox>
    where
        M: actix::Message<Result = Result<Value, LibraryError>> + Send + 'static,
    {
        match recipient.send(message).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(LibraryError::Type(message))) => Err(JsErrorBox::type_error(message)),
            Ok(Err(LibraryError::Generic(message) | LibraryError::Unrecognized(message))) => {
                Err(JsErrorBox::generic(message))
            }
            Err(error) => Err(JsErrorBox::generic(format!(
                "the library is unavailable: {error}"
            ))),
        }
    }
}

#[op2]
#[serde]
async fn op_plugin_library_games_list(
    state: Rc<RefCell<OpState>>,
    #[serde] query: polymer_library::GameQuery,
) -> Result<serde_json::Value, JsErrorBox> {
    let library = LibraryBinding::library(&state)?;
    LibraryBinding::call(library.games_list, GamesList { query }).await
}

#[op2]
#[serde]
async fn op_plugin_library_games_get(
    state: Rc<RefCell<OpState>>,
    #[string] id: String,
) -> Result<serde_json::Value, JsErrorBox> {
    let library = LibraryBinding::library(&state)?;
    LibraryBinding::call(library.games_get, GamesGet { id }).await
}

#[op2]
#[serde]
async fn op_plugin_library_launchables_get(
    state: Rc<RefCell<OpState>>,
    #[string] id: String,
) -> Result<serde_json::Value, JsErrorBox> {
    let library = LibraryBinding::library(&state)?;
    LibraryBinding::call(library.launchables_get, LaunchablesGet { id }).await
}

deno_core::extension!(polymer_plugin_library,
    ops = [
        op_plugin_library_games_list,
        op_plugin_library_games_get,
        op_plugin_library_launchables_get,
    ],
    esm_entry_point = "ext:polymer_plugin_library/00_library.js",
    esm = [dir "library/js", "00_library.js"],
    options = { binding: LibraryBinding },
    state = |state, options| state.put(options.binding),
);

pub(crate) fn extension(binding: LibraryBinding) -> deno_core::Extension {
    polymer_plugin_library::init(binding)
}
