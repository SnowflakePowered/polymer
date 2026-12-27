import type { BatteryStatus, NetworkStatus, SystemApi } from "./polymer";

export type DeviceStatus = Readonly<{
  battery: BatteryStatus | null;
  network: NetworkStatus | null;
}>;

export class DeviceStatusMonitor extends EventTarget {
  private static instances = new WeakMap<SystemApi, DeviceStatusMonitor>();
  private current: DeviceStatus = { battery: null, network: null };
  private serialized = "";
  private timer: ReturnType<typeof setInterval> | undefined;
  private refs = 0;

  constructor(
    private readonly sys: SystemApi = window.Polymer.sys,
    private readonly intervalMs = 5000,
  ) {
    super();
  }

  static shared(sys: SystemApi = window.Polymer.sys, intervalMs = 5000): DeviceStatusMonitor {
    let instance = DeviceStatusMonitor.instances.get(sys);
    if (!instance) {
      instance = new DeviceStatusMonitor(sys, intervalMs);
      DeviceStatusMonitor.instances.set(sys, instance);
    }
    return instance;
  }

  get status(): DeviceStatus {
    return this.current;
  }

  retain(): () => void {
    if (this.refs++ === 0) {
      void this.poll();
      this.timer = setInterval(() => void this.poll(), this.intervalMs);
    }
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--this.refs === 0) {
        clearInterval(this.timer);
        this.timer = undefined;
      }
    };
  }

  async poll(): Promise<DeviceStatus> {
    const [battery, network] = await Promise.all([
      this.sys.battery().catch(() => null),
      this.sys.network().catch(() => null),
    ]);
    const next: DeviceStatus = { battery, network };
    const encoded = JSON.stringify(next);
    if (encoded !== this.serialized) {
      this.serialized = encoded;
      this.current = next;
      this.dispatchEvent(new Event("change"));
    }
    return this.current;
  }
}
