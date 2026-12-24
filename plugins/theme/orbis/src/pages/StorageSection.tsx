import { For, Show, createResource, createSignal, onCleanup, onMount } from "solid-js";
import { useSearchParams } from "@solidjs/router";
import type { ConsoleStorageVolume, DepotType, Job, StorageArtifact, StorageRemovalPlan } from "@polymer-fe/frontend";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Dialog, OptionStrip, Row } from "../ui/controls";

const DEPOTS: Record<DepotType, string> = { system: "System title", app: "Application", appcontent: "Downloadable content", appupdate: "Update" };
const size = (bytes: number) => bytes >= 1073741824 ? `${(bytes / 1073741824).toFixed(2)} GB` : `${(bytes / 1048576).toFixed(1)} MB`;
const installing = (job: Job) => job.kind === "install" && (job.state === "queued" || job.state === "running");
const describe = (artifact: StorageArtifact) => [DEPOTS[artifact.depotType], artifact.version && `Version ${artifact.version}`, `${artifact.fileCount.toLocaleString()} files`, size(artifact.byteLength)].filter(Boolean).join(" · ");

function Volume(props: { volume: ConsoleStorageVolume; installs: Job[]; bootstrap: boolean; busy: boolean; revision: number; run(action: () => Promise<unknown>): Promise<void> }) {
  const shell = useShell();
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [recovering, setRecovering] = createSignal(false);
  const [inspection, { refetch }] = createResource(() => [props.volume, props.revision] as const, ([volume]) => volume.inspect());
  const checked = () => inspection.loading ? undefined : inspection();
  const total = () => (checked()?.artifacts ?? []).reduce((sum, artifact) => sum + artifact.byteLength, 0);
  const run = (action: () => Promise<unknown>) => props.run(async () => { await action(); await refetch(); });
  const launching = () => {
    const draft = shell.state.draft;
    return draft?.platform === props.volume.platform ? { path: draft.path, name: draft.name, platform: draft.platform, emulator: draft.selectedEmulator } : undefined;
  };
  const summary = () => inspection.error ? String(inspection.error) : `${checked()?.artifacts.length ?? "…"} title${checked()?.artifacts.length === 1 ? "" : "s"} · ${size(total())}`;
  return <>
    <Show when={checked()?.dirty}><Row icon="refresh" caption="Uncommitted changes" label="Recover this storage before launching or installing.">
      <ActionButton tone="yellow" label="Recover" focusable onClick={() => setRecovering(true)} />
    </Row></Show>
    <Row icon="storage" caption={summary()} label={props.volume.label ?? "Internal storage"}>
      <Show when={props.bootstrap && checked()?.minimal === false}><ActionButton tone="cyan" label="Complete setup" focusable onClick={() => void run(() => props.volume.bootstrap())} /></Show>
      <Show when={launching()}><ActionButton tone="green" icon="play" label="Continue launch" focusable onClick={() => void shell.start(launching()!)} /></Show>
    </Row>
    <For each={props.installs}>{install => <div class="ob-row">
      <Show when={install.icon} fallback={<span class="ob-row-banner" />}>{icon => <img class="ob-row-banner" src={icon()} alt="" />}</Show>
      <div class="ob-row-text"><small>{install.message ?? "Waiting to install"}</small><span>{install.title}</span>
        <div class="ob-progress"><span style={{ width: `${install.total ? Math.round((install.completed ?? 0) / install.total * 100) : 0}%` }} /></div>
      </div>
    </div>}</For>
    <h2 class="ob-heading">Installed titles</h2>
    <Show when={checked()} fallback={<Row icon="storage" label="Checking storage…" />}>{inspected =>
      <Show when={inspected().artifacts.length} fallback={<Row icon="storage" label="No titles installed. Drop a title package onto Polymer to install it." />}>
        <For each={inspected().artifacts}>{artifact => <Row icon={artifact.depotType === "system" ? "settings" : "gamepad"} image={artifact.icons[0]} caption={describe(artifact)} label={artifact.label}>
          <ActionButton tone="red" icon="delete" label="Uninstall" focusable onClick={() => void run(async () => setPlan(await props.volume.artifacts.planRemoval([artifact.id])))} />
        </Row>}</For>
      </Show>
    }</Show>
    <Dialog open={recovering()} title="Recover storage?" onClose={() => setRecovering(false)} buttons={<>
      <ActionButton tone="gray" label="Cancel" focusable onClick={() => setRecovering(false)} />
      <ActionButton tone="yellow" label="Recover" focusable data-autofocus onClick={() => { setRecovering(false); void run(() => props.volume.recover()); }} />
    </>}><p>Discard uncommitted changes to {props.volume.label ?? platformName(props.volume.platform)}? Installed titles and saves are kept.</p></Dialog>
    <Dialog open={!!plan()} title="Uninstall" onClose={() => setPlan(undefined)} buttons={<>
      <ActionButton tone="gray" label="Cancel" focusable onClick={() => setPlan(undefined)} />
      <Show when={plan()?.affected.length} fallback={<ActionButton tone="red" label="Uninstall" focusable data-autofocus onClick={() => { const removal = plan()!; setPlan(undefined); void run(() => props.volume.artifacts.uninstall(removal)); }} />}>
        <ActionButton tone="red" label="Include dependents" focusable data-autofocus onClick={() => void run(async () => setPlan(await props.volume.artifacts.planRemoval([...plan()!.requested, ...plan()!.affected])))} />
      </Show>
    </>}>
      <p>Remove {plan()?.requested.join(", ")} from this storage?</p>
      <Show when={plan()?.affected.length}><p>These titles depend on it and must be removed too: {plan()!.affected.join(", ")}.</p></Show>
    </Dialog>
  </>;
}

/** The consoles' system storage: installed titles, installs in progress, setup and recovery. */
export function StorageSection() {
  const shell = useShell();
  const requested = useSearchParams<{ platform?: string }>()[0].platform;
  const [volumes, setVolumes] = createSignal<ConsoleStorageVolume[]>();
  const [bootstrappable, setBootstrappable] = createSignal<string[]>([]);
  const [installs, setInstalls] = createSignal<Job[]>([]);
  const [chosen, setChosen] = createSignal(requested ?? "");
  const [busy, setBusy] = createSignal(false);
  const [revision, setRevision] = createSignal(0);
  const load = async () => setVolumes(await window.Polymer.consolestorage.Storage.list({ kind: "nand" }));
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    setBusy(true);
    try { await action(); } catch (error) { shell.fail(error); } finally { setBusy(false); await load().catch(shell.fail); }
  };
  const systems = () => [...new Set([...(volumes() ?? []).map(volume => volume.platform), ...installs().flatMap(job => job.subject.platform ?? []), ...requested ? [requested] : []])];
  const system = () => systems().includes(chosen()) ? chosen() : systems()[0] ?? "";
  const volume = () => volumes()?.find(item => item.platform === system());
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
  return <Show when={volumes()} fallback={<Row icon="storage" label="Checking system storage…" />}>
    <Show when={systems().length} fallback={<Row icon="storage" label="System storage is created when you install a title or set up a console." />}>
      <OptionStrip label="System" value={system()} options={systems().map(value => ({ value, label: platformName(value) }))} onChange={setChosen} />
      <Show when={volume()} keyed fallback={<Row icon="storage" label="This system's storage appears when its first install finishes." />}>{current =>
        <Volume volume={current} installs={installs().filter(job => job.subject.storage === current.id || job.subject.platform === system())} bootstrap={bootstrappable().includes(system())} busy={busy()} revision={revision()} run={run} />
      }</Show>
    </Show>
  </Show>;
}
