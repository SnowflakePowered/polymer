use super::{CredentialsBinding, SessionRequest, SessionResponse};
use deno_core::{OpState, op2};
use deno_error::JsErrorBox;
use std::{cell::RefCell, rc::Rc};

#[op2]
#[serde]
async fn op_credentials_get(
    state: Rc<RefCell<OpState>>,
    #[string] id: String,
) -> Result<Option<serde_json::Value>, JsErrorBox> {
    let binding = state.borrow().borrow::<CredentialsBinding>().clone();
    binding
        .get(&id)
        .await
        .map_err(|error| JsErrorBox::generic(error.to_string()))
}

#[op2]
#[serde]
async fn op_credentials_session_fetch(
    state: Rc<RefCell<OpState>>,
    #[serde] request: SessionRequest,
) -> Result<SessionResponse, JsErrorBox> {
    let session = state
        .borrow()
        .borrow::<CredentialsBinding>()
        .session
        .clone()
        .ok_or_else(|| JsErrorBox::type_error("no login session is open in this call"))?;
    let url =
        url::Url::parse(&request.url).map_err(|error| JsErrorBox::type_error(error.to_string()))?;
    let origin = url.origin().ascii_serialization();
    if !session.origins.contains(&origin) {
        return Err(JsErrorBox::type_error(format!(
            "session.fetch is limited to the credential's origins, not {origin}"
        )));
    }
    session
        .session
        .fetch(request)
        .await
        .map_err(JsErrorBox::generic)
}

deno_core::extension!(polymer_credentials,
    ops = [op_credentials_get, op_credentials_session_fetch],
    esm_entry_point = "ext:polymer_credentials/00_credentials.js",
    esm = [dir "credentials", "00_credentials.js"],
    options = { binding: CredentialsBinding },
    state = |state, options| { state.put(options.binding); },
);

pub(crate) fn extension(binding: CredentialsBinding) -> deno_core::Extension {
    polymer_credentials::init(binding)
}
