import { Show, createSignal } from "solid-js";
import type { ConsoleStorageVolume, StorageArtifact, StorageRemovalPlan } from "@polymer-fe/frontend";
import { BannerImage, Button, DetailList, Dialog, ErrorState } from "../../ui";

export type InstalledTitle = { volume: ConsoleStorageVolume; artifact: StorageArtifact; dirty: boolean; nand: string };
export const megabytes = (bytes: number) => `${(bytes / 1048576).toFixed(1)} MB`;

export function TitleDetails(props: { title: InstalledTitle; onClose(): void; onRemoved(): void }) {
  const { volume, artifact, dirty, nand } = props.title;
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  let cancel!: HTMLButtonElement;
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
        requestAnimationFrame(() => cancel.focus());
      }
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  return <Dialog open class="horizon-title-dialog" title={plan() ? `Uninstall ${artifact.label}?` : artifact.label} pending={busy()} onOpenChange={open => { if (!open) close(); }}
    initialFocus={() => cancel} returnFocus={() => document.querySelector<HTMLElement>(`[data-entry="${CSS.escape(volume.id + ":" + artifact.id)}"]`)} actions={<>
      <Button ref={cancel} disabled={busy()} onClick={close}>{plan() ? "Cancel" : "Back"}</Button>
      <Button appearance="danger" disabled={dirty} pending={busy()} onClick={() => void uninstall()}>
        {plan()?.affected.length ? "Include affected titles" : plan() ? "Confirm uninstall" : "Uninstall…"}
      </Button>
    </>}>
    <Show when={plan()} fallback={<>
      <Show when={artifact.icons.at(-1)}>{icon => <BannerImage class="horizon-management-preview" src={icon()} />}</Show>
      <DetailList items={[
        { label: "NAND", value: nand }, { label: "Title ID", value: artifact.id },
        { label: "Type", value: depotTypes[artifact.depotType] }, { label: "Version", value: artifact.version || "—" },
        { label: "Installed size", value: megabytes(artifact.byteLength) }, { label: "Files", value: String(artifact.fileCount) },
        { label: "Installed", value: Date.parse(artifact.installed) > 0 ? new Date(artifact.installed).toLocaleDateString() : "Unknown" },
      ]} />
      <Show when={dirty}><ErrorState message="Recover this NAND before uninstalling titles." /></Show>
    </>}>{removal => <>
      <p>Remove {removal().requested.join(", ")} from {nand}?</p>
      <Show when={removal().affected.length}><p>Also affects: {removal().affected.join(", ")}. Review these titles before including them.</p></Show>
    </>}</Show>
    <Show when={error()}><ErrorState message={error()} /></Show>
  </Dialog>;
}

export const depotTypes = { system: "System title", app: "Application", appcontent: "Downloadable content", appupdate: "Update" };
