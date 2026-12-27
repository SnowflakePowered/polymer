import { For, Show, createMemo, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { useSearchParams } from "@solidjs/router";
import type { ConsoleStorageVolume, DepotType, Job, StorageArtifact, StorageInspection, StorageRemovalPlan } from "@polymer-fe/frontend";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementRow } from "./ManagementRow";
import { Screen, ScreenHeader, DetailList, Button, ActionGroup, Dialog, ConfirmDialog, EmptyState, ErrorState, Progress, Spinner, BannerImage } from "../../ui";
import { useShell } from "../../app/shell-context";

const depotTypes: Record<DepotType, string> = { system: "System title", app: "Application", appcontent: "Downloadable content", appupdate: "Update" };
const megabytes = (bytes: number) => `${(bytes / 1048576).toFixed(1)} MB`;
const installedOn = (artifact: StorageArtifact) => Date.parse(artifact.installed) > 0 ? new Date(artifact.installed).toLocaleDateString() : "Unknown";

const installing = (job: Job) => job.kind === "install" && (job.state === "queued" || job.state === "running");

function NandRow(props: { volume: ConsoleStorageVolume; onOpen(): void }) {
  const [summary] = createResource(() => props.volume, async volume => {
    const { artifacts, dirty } = await volume.inspect();
    const size = megabytes(artifacts.reduce((total, item) => total + item.byteLength, 0));
    return [dirty && "Recovery required", `${artifacts.length} installed title${artifacts.length === 1 ? "" : "s"}`, size].filter(Boolean).join(" · ");
  });
  return <ManagementRow id={props.volume.id} title={props.volume.label || "Default NAND"} fallback="storage"
    description={summary.error ? String(summary.error) : summary() ?? "Checking NAND…"} onOpen={props.onOpen} />;
}

export function StoragePage() {
  const shell = useShell();
  const [query] = useSearchParams();
  const [platforms, setPlatforms] = createSignal<string[]>([]);
  const [platform, setPlatform] = createSignal(query.platform || "");
  const [loaded, setLoaded] = createSignal(false);
  const [volumes, setVolumes] = createSignal<ConsoleStorageVolume[]>([]);
  let page!: HTMLDivElement;
  const [volumeId, setVolumeId] = createSignal("");
  const available = createMemo(() => volumes().filter(volume => volume.platform === platform()));
  const current = createMemo(() => available().find(volume => volume.id === volumeId()));
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [confirmRecover, setConfirmRecover] = createSignal(false);
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const api = window.Polymer.consolestorage;
  const [installs, setInstalls] = createSignal<Job[]>([]);
  const systems = createMemo(() => [...new Set([...volumes().map(volume => volume.platform), ...installs().flatMap(install => install.subject.platform ?? [])])]);
  const [inspection, { refetch: reinspect }] = createResource<StorageInspection | undefined, ConsoleStorageVolume>(current, volume => volume.inspect().catch(reason => { setError(reason instanceof Error ? reason.message : String(reason)); return undefined; }));
  const checked = () => current() && !inspection.loading ? inspection() : undefined;
  const loadVolumes = async () => {
    const items = await api.Storage.list({ kind: "nand" });
    setVolumes(items);
    if (!platform() && systems().length) setPlatform(systems()[0]);
    setLoaded(true);
  };
  const refresh = async () => {
    await loadVolumes();
    if (current()) await reinspect();
  };
  const run = async (action: () => Promise<unknown>, refreshAfter = true) => {
    if (busy()) return;
    setBusy(true); setError("");
    try { await action(); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally {
      try { if (refreshAfter) await refresh(); }
      catch (reason) { if (!error()) setError(reason instanceof Error ? reason.message : String(reason)); }
      setBusy(false);
    }
  };
  const remove = async () => {
    const volume = current(), removal = plan();
    if (!volume || !removal || removal.affected.length || !checked() || checked()?.dirty) return;
    await volume.artifacts.uninstall(removal);
    setPlan(undefined);
  };
  onMount(() => {
    const listener = (event: Event) => {
      const install = (event as CustomEvent<Job>).detail;
      if (install.kind !== "install") return;
      const started = installing(install) && !installs().some(item => item.id === install.id);
      setInstalls(items => [...items.filter(item => item.id !== install.id), ...installing(install) ? [install] : []]);
      if (started || !installing(install)) void refresh().catch(reason => setError(String(reason)));
    };
    window.Polymer.jobs.addEventListener("jobchange", listener);
    onCleanup(() => window.Polymer.jobs.removeEventListener("jobchange", listener));
    void api.platforms().then(items => setPlatforms(items.map(item => item.platform))).catch(reason => setError(String(reason)));
    void (async () => {
      await window.Polymer.jobs.list().then(jobs => setInstalls(jobs.filter(installing))).catch(reason => setError(String(reason)));
      if (platform() && !await api.Storage.supports("nand", platform())) setPlatform("");
      await loadVolumes();
    })().catch(reason => setError(String(reason)));
  });

  const [artifactId, setArtifactId] = createSignal<string | null>(null);
  const pending = () => installs().filter(install => current() ? install.subject.storage === current()?.id : install.subject.platform === platform());
  const back = () => {
    if (!current()) return shell.leavePage();
    const id = volumeId();
    setVolumeId("");
    setArtifactId(null);
    queueMicrotask(() => page.querySelector<HTMLElement>(`[data-entry="${CSS.escape(id)}"]`)?.focus());
  };
  const artifact = () => checked()?.artifacts.find(item => item.id === artifactId()) ?? checked()?.artifacts[0];
  const systemItems = () => [...new Set([...systems(), ...platform() ? [platform()] : []])].map(value => ({ value, label: window.Polymer.machine(value)?.name ?? value }));
  return <div ref={page} class="horizon-storage-shell"><Screen class="horizon-storage" hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]}
    onAction={action => { if (action.type !== "back") return false; if (!busy()) back(); return true; }}>
    <ScreenHeader title={current() ? current()!.label || "Default NAND" : "System Storage"} />
    <Show when={shell.model.draft && shell.model.launcher.kind === "error"}><ErrorState message={shell.model.error} /></Show>
    <Show when={error()}><ErrorState message={error()} /></Show>
    <Show when={busy()}><Progress label="Storage operation" /></Show>
    <Show when={loaded()} fallback={<Show when={!error()}><Spinner label="Checking NANDs" /></Show>}>
      <Show when={systemItems().length} fallback={<EmptyState title="No titles installed" description="Drag a title package onto your library to install it." />}>
        <Show when={current()} fallback={
          <SettingsLayout label="Systems" autoFocus value={platform()} items={systemItems()} onValueChange={setPlatform}>
            <For each={available()}>{volume => <NandRow volume={volume} onOpen={() => setVolumeId(volume.id)} />}</For>
            <For each={pending()}>{install => <Progress label={install.title} completed={install.completed ?? undefined} total={install.total ?? undefined} />}</For>
            <Show when={!available().length && !pending().length}><EmptyState title="No NANDs" /></Show>
          </SettingsLayout>
        }>{volume =>
          <Show when={checked()} fallback={<Show when={inspection.loading}><Spinner label="Checking NAND" /></Show>}>{data =>
            <SettingsLayout label="Installed titles" autoFocus value={artifact()?.id ?? ""} onValueChange={setArtifactId}
              items={data().artifacts.length ? data().artifacts.map(item => ({ value: item.id, label: item.label, description: megabytes(item.byteLength) })) : [{ value: "", label: "Installed titles" }]}>
              <Show when={data().dirty}><ErrorState message="This NAND has uncommitted changes. Recover it before launching or installing contents."><Button disabled={busy()} onClick={() => setConfirmRecover(true)}>Recover NAND…</Button></ErrorState></Show>
              <Show when={platforms().includes(platform()) && !data().minimal}><Button disabled={busy() || data().dirty} onClick={() => void run(() => volume().bootstrap())}>Complete setup</Button></Show>
              <Show when={shell.model.draft?.platform === platform()}><Button disabled={busy() || data().dirty} onClick={() => shell.launchDraft()}>Continue launch</Button></Show>
              <For each={pending()}>{install => <>
                <p>{install.title} · {install.message ?? "Waiting to install"}</p>
                <Progress label={install.title} completed={install.completed ?? undefined} total={install.total ?? undefined} />
              </>}</For>
              <Show when={artifact()} fallback={<Show when={!pending().length}><EmptyState title="No titles installed" description="Drag a title package onto your library to install it." /></Show>}>{item => <>
                <Show when={item().icons.at(-1)}>{icon => <BannerImage class="horizon-management-preview" src={icon()} />}</Show>
                <DetailList items={[
                  { label: "Title ID", value: item().id }, { label: "Type", value: depotTypes[item().depotType] },
                  { label: "Version", value: item().version || "—" }, { label: "Installed size", value: megabytes(item().byteLength) },
                  { label: "Files", value: String(item().fileCount) }, { label: "Installed", value: installedOn(item()) },
                ]} />
                <ActionGroup><Button appearance="danger" disabled={busy() || data().dirty} onClick={() => void run(async () => setPlan(await volume().artifacts.planRemoval([item().id])), false)}>Uninstall</Button></ActionGroup>
              </>}</Show>
            </SettingsLayout>
          }</Show>
        }</Show>
      </Show>
    </Show>
    <ConfirmDialog open={confirmRecover()} pending={busy()} title="Recover NAND?" description={`Discard uncommitted changes to ${current()?.label ?? ""}? Successfully installed contents and separate save profiles are kept.`} confirmLabel="Discard changes and recover" onClose={() => setConfirmRecover(false)} onConfirm={() => void run(async () => { await current()!.recover(); setConfirmRecover(false); setPlan(undefined); })} />
    <Dialog open={!!plan()} onOpenChange={open => { if (!open && !busy()) setPlan(undefined); }} pending={busy()} title="Remove installed titles" actions={<><Button disabled={busy()} onClick={() => setPlan(undefined)}>Cancel</Button><Button appearance="danger" pending={busy()} disabled={!checked() || checked()?.dirty || !!plan()?.affected.length} onClick={() => void run(remove)}>Remove selected artifacts</Button></>}>
      <Show when={plan()}>{removal => <><p>Remove {removal().requested.join(", ")}?</p><Show when={removal().affected.length}><p>Also affects: {removal().affected.join(", ")}. Review these artifacts before including them.</p><Button disabled={busy()} onClick={() => void run(async () => setPlan(await current()!.artifacts.planRemoval([...removal().requested, ...removal().affected])), false)}>Include affected artifacts</Button></Show></>}</Show><Show when={error()}><ErrorState message={error()} /></Show>
    </Dialog>
  </Screen></div>;
}
