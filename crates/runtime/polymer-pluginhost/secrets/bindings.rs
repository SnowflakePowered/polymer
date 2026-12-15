use super::{SecretState, SecretsBinding};
use deno_core::{OpState, op2};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[op2]
#[serde]
async fn op_secrets_get(
    state: Rc<RefCell<OpState>>,
    #[string] id: String,
) -> Option<BTreeMap<String, String>> {
    let binding = state.borrow().borrow::<SecretsBinding>().clone();
    SecretState::global().get(&binding, &id).await
}

#[op2]
async fn op_secrets_invalidate(state: Rc<RefCell<OpState>>, #[string] id: String) {
    let plugin = state.borrow().borrow::<SecretsBinding>().plugin.clone();
    SecretState::global().invalidate(&plugin, &id).await;
}

#[op2]
#[serde]
fn op_secrets_hosts(state: &mut OpState) -> Vec<String> {
    let mut hosts = state
        .borrow::<SecretsBinding>()
        .declared
        .values()
        .flat_map(|declaration| declaration.hosts.iter().cloned())
        .collect::<Vec<_>>();
    hosts.sort();
    hosts.dedup();
    hosts
}

#[op2]
#[string]
fn op_secrets_scrub(#[string] host: String, #[string] text: String) -> String {
    SecretState::global().scrub(&host, text)
}

deno_core::extension!(polymer_secrets,
    ops = [op_secrets_get, op_secrets_invalidate, op_secrets_hosts, op_secrets_scrub],
    esm_entry_point = "ext:polymer_secrets/00_secrets.js",
    esm = [dir "secrets", "00_secrets.js"],
    options = { binding: SecretsBinding },
    state = |state, options| { state.put(options.binding); },
);

pub(crate) fn extension(binding: SecretsBinding) -> deno_core::Extension {
    polymer_secrets::init(binding)
}
