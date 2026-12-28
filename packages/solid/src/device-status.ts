import { createSignal, onSettled } from "solid-js";
import { DeviceStatusMonitor } from "@polymer-fe/frontend/device-status";

export function useDeviceStatus() {
  const monitor = DeviceStatusMonitor.shared();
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
