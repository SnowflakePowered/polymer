use deno_core::op2;

#[op2]
#[serde]
fn op_consolespec_machine(#[string] id: String) -> Option<consolespec::MachineSpec> {
    consolespec::MachineSpec::try_from(id.as_str()).ok()
}

#[op2]
#[serde]
fn op_consolespec_machines() -> Vec<consolespec::MachineSpec> {
    consolespec::MachineSpec::all().collect()
}

deno_core::extension!(polymer_consolespec,
    ops = [op_consolespec_machine, op_consolespec_machines],
    esm_entry_point = "ext:polymer_consolespec/00_consolespec.js",
    esm = [dir "machine_spec/js", "00_consolespec.js"],
);

pub(crate) fn extension() -> deno_core::Extension {
    polymer_consolespec::init()
}
