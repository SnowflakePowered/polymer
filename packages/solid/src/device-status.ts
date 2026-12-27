import { createSignal, onSettled } from "solid-js";
import { DeviceStatusMonitor } from "@polymer-fe/frontend/device-status";

export function useDeviceStatus(intervalMs = 5000) {
  const monitor = DeviceStatusMonitor.shared(window.Polymer.sys, intervalMs);
  const [status, setStatus] = createSignal(monitor.status);
  onSettled(() => {
    const changed = () => setStatus(monitor.status);
    monitor.addEventListener("change", changed);
    const release = monitor.retain();
    changed();
    return () => {
      monitor.removeEventListener("change", changed);
      release();
    };
  });
  return status;
}
