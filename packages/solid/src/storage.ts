import { createSignal, onSettled } from "solid-js";
import type { ConsoleStorageVolume, StorageRemovalPlan } from "@polymer-fe/frontend";
import { NandStorageController } from "@polymer-fe/frontend/storage";

export { DEPOTS } from "@polymer-fe/frontend/storage";

export function useNandStorage(failed: (error: unknown) => void) {
  const controller = new NandStorageController();
  const [revision, setRevision] = createSignal(0);
  const bump = () => setRevision(value => value + 1);
  const onError = (event: Event) => failed((event as CustomEvent<unknown>).detail);
  onSettled(() => {
    controller.addEventListener("change", bump);
    controller.addEventListener("error", onError);
    void controller.start();
    return () => {
      controller.removeEventListener("change", bump);
      controller.removeEventListener("error", onError);
      controller.dispose();
    };
  });
  return {
    revision,
    volumes: () => { revision(); return controller.volumes; },
    platforms: () => { revision(); return controller.platforms(); },
    bootstrappable: () => { revision(); return controller.bootstrappable; },
    installs: () => { revision(); return controller.installs; },
    busy: () => { revision(); return controller.busy; },
    volume: (platform: string) => { revision(); return controller.volume(platform); },
    inspection: (id: string) => { revision(); return controller.inspection(id); },
    canBootstrap: (platform: string) => { revision(); return controller.canBootstrap(platform); },
    installsFor: (platform: string, volumeId?: string) => { revision(); return controller.installsFor(platform, volumeId); },
    inspect: (volume: ConsoleStorageVolume) => controller.inspect(volume),
    bootstrap: (volume: ConsoleStorageVolume) => controller.bootstrap(volume),
    recover: (volume: ConsoleStorageVolume) => controller.recover(volume),
    planRemoval: (volume: ConsoleStorageVolume, ids: string[]) => controller.planRemoval(volume, ids),
    uninstall: (volume: ConsoleStorageVolume, plan: StorageRemovalPlan) => controller.uninstall(volume, plan),
    refresh: () => controller.refresh(),
  };
}
