import { For, Show, createEffect, createResource, createSignal, onCleanup, onMount } from "solid-js";
import type { ConsoleStorageVolume, DepotType, Job, StorageArtifact, StorageInspection, StorageRemovalPlan } from "@polymer-fe/frontend";
import { platformName, useShell } from "../app/shell";
import { Alert, Button, Picker, Row } from "../ui/controls";

const DEPOTS: Record<DepotType, string> = { system: "System title", app: "Application", appcontent: "Downloadable content", appupdate: "Update" };
const size = (bytes: number) => bytes >= 1073741824 ? `${(bytes / 1073741824).toFixed(2)} GB` : `${(bytes / 1048576).toFixed(1)} MB`;
const installing = (job: Job) => job.kind === "install" && (job.state === "queued" || job.state === "running");
const message = (reason: unknown) => reason instanceof Error ? reason.message : String(reason);

function Volume(props: { volume: ConsoleStorageVolume; installs: Job[]; bootstrap: boolean; busy: boolean; run(action: () => Promise<unknown>): Promise<void>; revision: number }) {
  const shell = useShell();
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [recovering, setRecovering] = createSignal(false);
  const [inspection, { refetch }] = createResource(() => [props.volume, props.revision] as const, ([volume]) => volume.inspect());
  const checked = (): StorageInspection | undefined => inspection.loading ? undefined : inspection();
  const needsSetup = () => props.bootstrap && checked()?.minimal === false;
  const resuming = () => shell.state.draft?.platform === props.volume.platform;
  const total = () => (checked()?.artifacts ?? []).reduce((sum, artifact) => sum + artifact.byteLength, 0);
  const run = (action: () => Promise<unknown>) => props.run(async () => { await action(); await refetch(); });
  const remove = () => run(async () => { const removal = plan(); if (removal && !removal.affected.length) await props.volume.artifacts.uninstall(removal); setPlan(undefined); });
  const include = () => run(async () => { const current = plan(); if (current) setPlan(await props.volume.artifacts.planRemoval([...current.requested, ...current.affected])); });
  const describe = (artifact: StorageArtifact) => [DEPOTS[artifact.depotType], artifact.version && `Version ${artifact.version}`, `${artifact.fileCount.toLocaleString()} files`,
    Date.parse(artifact.installed) > 0 && `Installed ${new Date(artifact.installed).toLocaleDateString()}`].filter(Boolean).join(" · ");
  const removal = () => {
    const current = plan();
    if (!current) return "";
    const base = `Remove ${current.requested.join(", ")} from this NAND?`;
    return current.affected.length ? `${base} These titles depend on it and must be removed too: ${current.affected.join(", ")}.` : base;
  };
  return <>
    <Show when={checked()?.dirty}><Row icon="storage" label="Uncommitted changes" caption="Recover this NAND before launching or installing content.">
      <Button tone="destructive" label="Recover NAND" disabled={props.busy} onClick={() => setRecovering(true)} />
    </Row></Show>
    <Row icon="storage" label={props.volume.label ?? "Internal NAND"} caption={inspection.error ? message(inspection.error) : `${checked()?.artifacts.length ?? "…"} titles · ${size(total())}`}>
      <Show when={needsSetup()}><Button label="Complete Setup" disabled={props.busy || checked()?.dirty} onClick={() => void run(() => props.volume.bootstrap())} /></Show>
      <Show when={resuming()}><Button tone="prominent" label="Continue Launch" disabled={props.busy || checked()?.dirty} onClick={() => void shell.launch()} /></Show>
    </Row>
    <Show when={props.installs.length}><h3 class="gl-source-header">Installing</h3><For each={props.installs}>{install =>
      <Row icon="gamepad" image={install.icon ?? undefined} label={install.title} caption={install.message ?? "Waiting to install"}>
        <div class="gl-progress" data-indeterminate={!install.total || undefined}><div style={{ width: `${install.total ? (install.completed ?? 0) / install.total * 100 : 100}%` }} /></div>
        <Show when={install.total}>{installTotal => <span class="gl-value">{Math.round((install.completed ?? 0) / installTotal() * 100)}%</span>}</Show>
      </Row>
    }</For></Show>
    <h3 class="gl-source-header">Installed Titles</h3>
    <Show when={checked()} fallback={<Row icon="refresh" label="Checking…" />}>{inspected => <Show when={inspected().artifacts.length} fallback={<Row icon="storage" label="No titles installed" caption="Drop a title package onto the library to install it." />}>
      <For each={inspected().artifacts}>{artifact => <Row icon={artifact.depotType === "system" ? "settings" : "gamepad"} image={artifact.icons[0]} label={artifact.label} caption={describe(artifact)}>
        <span class="gl-value">{size(artifact.byteLength)}</span>
        <Button tone="destructive" label="Uninstall" disabled={props.busy || inspected().dirty} onClick={() => void run(async () => setPlan(await props.volume.artifacts.planRemoval([artifact.id])))} />
      </Row>}</For>
    </Show>}</Show>
    <Alert open={recovering()} title="Recover NAND?" message={`Discard uncommitted changes to ${props.volume.label ?? platformName(props.volume.platform)}? Installed content and save profiles are kept.`}
      onClose={() => setRecovering(false)} actions={[
        { label: "Discard and Recover", role: "destructive", onClick: () => { setRecovering(false); void run(() => props.volume.recover()); } },
        { label: "Cancel", role: "cancel", autofocus: true, onClick: () => setRecovering(false) },
      ]} />
    <Alert open={!!plan()} title="Uninstall" message={removal()} onClose={() => { if (!props.busy) setPlan(undefined); }} actions={[
      plan()?.affected.length ? { label: "Include Dependent Titles", onClick: () => void include() } : { label: "Uninstall", role: "destructive", autofocus: true, onClick: () => void remove() },
      { label: "Cancel", role: "cancel", autofocus: !!plan()?.affected.length, onClick: () => setPlan(undefined) },
    ]} />
  </>;
}

export function StoragePage() {
  const shell = useShell();
  const [platform, setPlatform] = createSignal("");
  const [volumes, setVolumes] = createSignal<ConsoleStorageVolume[]>();
  const [bootstrappable, setBootstrappable] = createSignal<string[]>([]);
  const [installs, setInstalls] = createSignal<Job[]>([]);
  const [busy, setBusy] = createSignal(false);
  const [revision, setRevision] = createSignal(0);
  const load = async () => setVolumes(await window.Polymer.consolestorage.Storage.list({ kind: "nand" }));
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    setBusy(true);
    try { await action(); } catch (reason) { shell.fail(reason); } finally { setBusy(false); await load().catch(shell.fail); }
  };
  const systems = () => [...new Set([...(volumes() ?? []).map(volume => volume.platform), ...installs().flatMap(job => job.subject.platform ?? []), ...platform() ? [platform()] : []])];
  const active = () => platform() || systems()[0];
  createEffect(() => {
    const target = shell.state.storage;
    if (!target) return;
    setPlatform(target);
    shell.update("storage", null);
  });
  onMount(() => {
    const changed = (event: Event) => {
      const job = (event as CustomEvent<Job>).detail;
      if (job.kind !== "install") return;
      setInstalls(jobs => [...jobs.filter(item => item.id !== job.id), ...installing(job) ? [job] : []]);
      if (!installing(job)) { setRevision(value => value + 1); void load().catch(shell.fail); }
    };
    window.Polymer.jobs.addEventListener("jobchange", changed);
    onCleanup(() => window.Polymer.jobs.removeEventListener("jobchange", changed));
    void window.Polymer.jobs.list().then(jobs => setInstalls(jobs.filter(installing))).catch(shell.fail);
    void window.Polymer.consolestorage.platforms().then(items => setBootstrappable(items.map(item => item.platform))).catch(shell.fail);
    void load().catch(shell.fail);
  });
  return <Show when={volumes()} fallback={<Row icon="refresh" label="Checking system storage…" />}>
    <Show when={systems().length} fallback={<Row icon="storage" label="No system storage" caption="System storage is created when you install a title or set up a console." />}>
      <Picker label="System" value={active()} options={systems().map(system => ({ value: system, label: platformName(system) }))} onChange={setPlatform} />
      <Show when={volumes()!.find(volume => volume.platform === active())} fallback={<Row icon="storage" label="Waiting for installation" caption="This system's storage appears when its first install finishes." />}>{volume =>
        <Volume volume={volume()} installs={installs().filter(job => job.subject.storage === volume().id || job.subject.platform === active())} bootstrap={bootstrappable().includes(active())} busy={busy()} run={run} revision={revision()} />
      }</Show>
    </Show>
  </Show>;
}
