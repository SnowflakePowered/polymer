import { op_consolespec_machine, op_consolespec_machines } from "ext:core/ops";

const consolespec = Object.freeze({
  machine: id => op_consolespec_machine(String(id)),
  machines: () => op_consolespec_machines(),
});

Object.defineProperty(globalThis, "__polymerConsolespec", { value: consolespec });
