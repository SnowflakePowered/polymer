import { Show, createSignal, onMount } from "solid-js";
import type { ConsoleStorageVolume, StorageArtifact, StorageRemovalPlan } from "@polymer-fe/frontend";
import { Button, DetailList, Dialog, ErrorState, Screen, ScreenHeader } from "../../ui";
import { ManagementIcon } from "./ManagementRow";

export type InstalledTitle = { volume: ConsoleStorageVolume; artifact: StorageArtifact; dirty: boolean; nand: string };
export const megabytes = (bytes: number) => `${(bytes / 1048576).toFixed(1)} MB`;

export function TitleDetails(props: { title: InstalledTitle; onClose(): void; onRemoved(): void }) {
  const { volume, artifact, dirty, nand } = props.title;
  const icon = { src: artifact.icons.at(-1), fallback: artifact.depotType === "system" ? "settings" : "gamepad" } as const;
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  let back!: HTMLButtonElement, remove!: HTMLButtonElement, cancel!: HTMLButtonElement;
  onMount(() => queueMicrotask(() => back.focus()));
  const close = () => {
    if (busy()) return;
    if (!plan()) return props.onClose();
    setPlan(undefined);
    setError("");
  };
  const uninstall = async () => {
    if (busy() || dirty) return;
    const removal = plan();
    setBusy(true); setError("");
    try {
      if (removal && !removal.affected.length) {
        await volume.artifacts.uninstall(removal);
        props.onRemoved();
      } else {
        const ids = removal ? [...removal.requested, ...removal.affected] : [artifact.id];
        setPlan(await volume.artifacts.planRemoval(ids));
        requestAnimationFrame(() => cancel?.focus());
      }
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  return <Screen class="horizon-storage" hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]}
    onAction={action => { if (action.type !== "back") return false; close(); return true; }}>
    <ScreenHeader title={artifact.label} icon={<ManagementIcon {...icon} />} />
    <div class="horizon-title-page">
      <div class="horizon-title-art">
        <ManagementIcon {...icon} />
        <span>{window.Polymer.machine(volume.platform)?.name ?? volume.platform}</span>
      </div>
      <section class="horizon-title-info" aria-label="Title details">
        <DetailList items={[
          { label: "NAND", value: nand }, { label: "Title ID", value: artifact.id },
          { label: "Type", value: depotTypes[artifact.depotType] }, { label: "Version", value: artifact.version || "—" },
          { label: "Installed size", value: megabytes(artifact.byteLength) }, { label: "Files", value: String(artifact.fileCount) },
          { label: "Installed", value: Date.parse(artifact.installed) > 0 ? new Date(artifact.installed).toLocaleDateString() : "Unknown" },
        ]} />
        <Show when={dirty}><ErrorState message="Recover this NAND before uninstalling titles." /></Show>
        <Show when={error() && !plan()}><ErrorState message={error()} /></Show>
        <div class="horizon-title-actions">
          <Button ref={back} disabled={busy()} onClick={close}>Back</Button>
          <Button ref={remove} appearance="danger" disabled={dirty} pending={busy() && !plan()} onClick={() => void uninstall()}>Uninstall...</Button>
        </div>
      </section>
    </div>
    <Show when={plan()}>{removal =>
      <Dialog open class="horizon-title-dialog" title={`Uninstall ${artifact.label}?`} pending={busy()} onOpenChange={open => { if (!open) close(); }}
        initialFocus={() => cancel} returnFocus={() => remove} actions={<>
          <Button ref={cancel} disabled={busy()} onClick={close}>Cancel</Button>
          <Button appearance="danger" pending={busy()} onClick={() => void uninstall()}>
            {removal().affected.length ? "Include affected titles" : "Confirm uninstall"}
          </Button>
        </>}>
        <p>Remove {removal().requested.join(", ")} from {nand}?</p>
        <Show when={removal().affected.length}><p>Also affects {removal().affected.join(", ")}. Review these titles before including them.</p></Show>
        <Show when={error()}><ErrorState message={error()} /></Show>
      </Dialog>
    }</Show>
  </Screen>;
}

export const depotTypes = { system: "System title", app: "Application", appcontent: "Downloadable content", appupdate: "Update" };
