import { ListModel } from "../models/listmodel";

/** Pegasus's `Internal` object: the connected gamepads and system actions. */
export class PegasusInternal {
  readonly system = { quit: () => void window.Polymer.sys.quit(), reboot() {}, shutdown() {}, suspend() {} };
  readonly gamepad = { devices: new ListModel() };

  constructor() {
    this.refresh();
    window.Polymer.controllers.addEventListener("statechange", this.refresh);
  }

  dispose() {
    window.Polymer.controllers.removeEventListener("statechange", this.refresh);
  }

  private readonly refresh = () => {
    this.gamepad.devices.clear();
    this.gamepad.devices.append(window.Polymer.controllers.connected.map((device, index) => ({ deviceId: device.index ?? index, deviceIndex: index, name: device.name })));
  };
}
