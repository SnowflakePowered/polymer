import type { BatteryStatus, NetworkStatus, SystemApi } from "./polymer";

export type DeviceStatus = Readonly<{
  battery: BatteryStatus | null;
  network: NetworkStatus | null;
}>;

export class DeviceStatusMonitor extends EventTarget {
  private static instances = new WeakMap<SystemApi, DeviceStatusMonitor>();
  private current: DeviceStatus = { battery: null, network: null };
  private listeners?: AbortController;
  private refs = 0;

  constructor(private readonly sys: SystemApi = window.Polymer.sys) {
    super();
  }

  static shared(sys: SystemApi = window.Polymer.sys): DeviceStatusMonitor {
    let instance = DeviceStatusMonitor.instances.get(sys);
    if (!instance) {
      instance = new DeviceStatusMonitor(sys);
      DeviceStatusMonitor.instances.set(sys, instance);
    }
    return instance;
  }

  get status(): DeviceStatus {
    return this.current;
  }

  retain(): () => void {
    if (this.refs++ === 0) {
      this.listeners = new AbortController();
      const { signal } = this.listeners;
      const initial = this.current;
      this.sys.addEventListener("systembatterychanged", event => this.update({ battery: event.detail }), { signal });
      this.sys.addEventListener("systemnetworkchanged", event => this.update({ network: event.detail }), { signal });
      void this.sys.battery().then(battery => {
        if (!signal.aborted && this.current.battery === initial.battery) this.update({ battery });
      });
      void this.sys.network().then(network => {
        if (!signal.aborted && this.current.network === initial.network) this.update({ network });
      });
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--this.refs === 0) {
        this.listeners?.abort();
      }
    };
  }

  private update(change: Partial<DeviceStatus>) {
    this.current = { ...this.current, ...change };
    this.dispatchEvent(new Event("change"));
  }
}
