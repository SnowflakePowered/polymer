import type { BatteryStatus, NetworkStatus } from "@polymer-fe/frontend";

const POLL_INTERVAL = 2500;

/** The host's battery and network state, polled for the lifetime of the shell. */
export class DeviceStatus {
  static readonly shared = new DeviceStatus();
  battery: BatteryStatus | null = null;
  network: NetworkStatus | null = null;
  private listeners = new Set<() => void>();

  private constructor() {
    void this.poll();
    setInterval(() => void this.poll(), POLL_INTERVAL);
  }

  get percent() {
    const level = this.battery?.level;
    return level === null || level === undefined ? null : Math.round(level * 100);
  }

  watch(listener: () => void) {
    this.listeners.add(listener);
    return () => void this.listeners.delete(listener);
  }

  private async poll() {
    const [battery, network] = await Promise.all([window.Polymer.sys.battery(), window.Polymer.sys.network()]);
    if (JSON.stringify([battery, network]) === JSON.stringify([this.battery, this.network])) return;
    [this.battery, this.network] = [battery, network];
    this.listeners.forEach(listener => listener());
  }
}
