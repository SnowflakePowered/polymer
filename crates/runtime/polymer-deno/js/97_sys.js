import { op_sys_battery, op_sys_info, op_sys_network } from "ext:core/ops";

const info = op_sys_info();

globalThis.__polymerSys = Object.freeze({
  osIdentifier: info.osIdentifier,
  graphicsApis: Object.freeze(info.graphicsApis),
  pid: info.pid,
  battery: () => op_sys_battery(),
  network: () => op_sys_network(),
});
