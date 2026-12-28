import type { BatteryStatus, NetworkStatus } from "@polymer-fe/frontend";
import { DeviceStatusMonitor } from "@polymer-fe/frontend/device-status";

export class DeviceStatus {
  static readonly shared = new DeviceStatus();
  private readonly monitor = DeviceStatusMonitor.shared();

  private constructor() {
    this.monitor.retain();
  }

  get battery(): BatteryStatus | null {
    return this.monitor.status.battery;
  }

  get network(): NetworkStatus | null {
    return this.monitor.status.network;
  }

  get percent() {
    const level = this.battery?.level;
    return level === null || level === undefined ? null : Math.round(level * 100);
  }

  watch(listener: () => void) {
    this.monitor.addEventListener("change", listener);
    return () => this.monitor.removeEventListener("change", listener);
  }
}
