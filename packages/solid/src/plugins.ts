import { createSignal, onSettled } from "solid-js";
import type { PluginPackage } from "@polymer-fe/frontend";
import { PluginPackageManager } from "@polymer-fe/frontend/plugins";

export type { PackageProgress, PackageReview } from "@polymer-fe/frontend/plugins";

export function usePluginManager(failed: (error: unknown) => void) {
  const manager = new PluginPackageManager();
  const [revision, setRevision] = createSignal(0);
  const bump = () => setRevision(value => value + 1);
  const onError = (event: Event) => failed((event as CustomEvent<unknown>).detail);
  onSettled(() => {
    manager.addEventListener("change", bump);
    manager.addEventListener("error", onError);
    void manager.start();
    return () => {
      manager.removeEventListener("change", bump);
      manager.removeEventListener("error", onError);
      manager.dispose();
    };
  });
  return {
    packages: () => { revision(); return manager.packages; },
    loading: () => { revision(); return manager.loading; },
    refreshing: () => { revision(); return manager.refreshing; },
    busy: () => { revision(); return manager.busy; },
    progress: () => { revision(); return manager.progress; },
    review: () => { revision(); return manager.review; },
    refresh: () => void manager.refresh(),
    requestInstall: (pkg: PluginPackage) => void manager.requestInstall(pkg),
    requestRemove: (pkg: PluginPackage) => manager.requestRemove(pkg),
    updateAll: () => void manager.updateAll(),
    setAutoUpdate: (pkg: PluginPackage, enabled: boolean) => void manager.setAutoUpdate(pkg, enabled),
    importLocal: (owner: string | null, folder: boolean) => void manager.importLocal(owner, folder),
    confirm: () => void manager.confirm(),
    dismissReview: () => manager.dismissReview(),
  };
}
