import { For, Show, createEffect, createTrackedEffect, createSignal } from "solid-js";
import type { ConsoleStorageVolume, Job, StorageArtifact, StorageRemovalPlan } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { platformName } from "@polymer-fe/frontend/platform";
import { DEPOTS, useNandStorage } from "@polymer-fe/solid/storage";
import { useShell } from "../app/shell";
import { Alert, Button, Picker, Row } from "../ui/controls";

function Volume(props: { volume: ConsoleStorageVolume; installs: Job[]; bootstrap: boolean; storage: ReturnType<typeof useNandStorage> }) {
  const shell = useShell();
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [recovering, setRecovering] = createSignal(false);
  createEffect(() => props.volume, volume => { void props.storage.inspect(volume); });
  const checked = () => props.storage.inspection(props.volume.id);
  const needsSetup = () => props.bootstrap && checked()?.minimal === false;
  const resuming = () => shell.state.draft?.platform === props.volume.platform;
  const total = () => (checked()?.artifacts ?? []).reduce((sum, artifact) => sum + artifact.byteLength, 0);
  const remove = async () => {
    const removal = plan();
    if (removal && !removal.affected.length) await props.storage.uninstall(props.volume, removal);
    setPlan(undefined);
  };
  const include = async () => {
    const current = plan();
    if (current) setPlan(await props.storage.planRemoval(props.volume, [...current.requested, ...current.affected]));
  };
  const describe = (artifact: StorageArtifact) => [DEPOTS[artifact.depotType], artifact.version,
    Date.parse(artifact.installed) > 0 && new Date(artifact.installed).toLocaleDateString()].filter(Boolean).join(" · ");
  const removal = () => {
    const current = plan();
    if (!current) return "";
    const base = `Remove ${current.requested.join(", ")} from this NAND?`;
    return current.affected.length ? `${base} These titles depend on it and must be removed too: ${current.affected.join(", ")}.` : base;
  };
  return <>
    <Show when={checked()?.dirty}><Row icon="storage" label="Uncommitted changes" caption="Recover this NAND before launching or installing content.">
      <Button tone="destructive" label="Recover NAND" disabled={props.storage.busy()} onClick={() => setRecovering(true)} />
    </Row></Show>
    <Row icon="storage" label={props.volume.label ?? "Internal NAND"} caption={`${checked()?.artifacts.length ?? "…"} titles · ${formatBytes(total())}`}>
      <Show when={needsSetup()}><Button label="Complete Setup" disabled={props.storage.busy() || checked()?.dirty} onClick={() => void props.storage.bootstrap(props.volume)} /></Show>
      <Show when={resuming()}><Button tone="prominent" label="Continue Launch" disabled={props.storage.busy() || checked()?.dirty} onClick={() => void shell.launch()} /></Show>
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
        <span class="gl-value">{formatBytes(artifact.byteLength)}</span>
        <Button tone="destructive" label="Uninstall" disabled={props.storage.busy() || inspected().dirty} onClick={() => void props.storage.planRemoval(props.volume, [artifact.id]).then(setPlan)} />
      </Row>}</For>
    </Show>}</Show>
    <Alert open={recovering()} title="Recover NAND?" message={`Discard uncommitted changes to ${props.volume.label ?? platformName(props.volume.platform)}? Installed content and save profiles are kept.`}
      onClose={() => setRecovering(false)} actions={[
        { label: "Discard and Recover", role: "destructive", onClick: () => { setRecovering(false); void props.storage.recover(props.volume); } },
        { label: "Cancel", role: "cancel", autofocus: true, onClick: () => setRecovering(false) },
      ]} />
    <Alert open={!!plan()} title="Uninstall" message={removal()} onClose={() => { if (!props.storage.busy()) setPlan(undefined); }} actions={[
      plan()?.affected.length ? { label: "Include Dependent Titles", onClick: () => void include() } : { label: "Uninstall", role: "destructive", autofocus: true, onClick: () => void remove() },
      { label: "Cancel", role: "cancel", autofocus: !!plan()?.affected.length, onClick: () => setPlan(undefined) },
    ]} />
  </>;
}

export function StoragePage() {
  const shell = useShell();
  const storage = useNandStorage(shell.fail);
  const [platform, setPlatform] = createSignal("");
  const systems = () => [...new Set([...storage.platforms(), ...(platform() ? [platform()] : [])])];
  const active = () => platform() || systems()[0];
  createTrackedEffect(() => {
    const target = shell.state.storage;
    if (!target) return;
    setPlatform(target);
    shell.update(state => { state.storage = null; });
  });
  return <Show when={storage.volumes()} fallback={<Row icon="refresh" label="Checking system storage…" />}>
    <Show when={systems().length} fallback={<Row icon="storage" label="No system storage" caption="System storage is created when you install a title or set up a console." />}>
      <Picker label="System" value={active()} options={systems().map(system => ({ value: system, label: platformName(system) }))} onChange={setPlatform} />
      <Show when={storage.volume(active())} fallback={<Row icon="storage" label="Waiting for installation" caption="This system's storage appears when its first install finishes." />}>{volume =>
        <Volume volume={volume()} installs={storage.installsFor(active(), volume().id)} bootstrap={storage.canBootstrap(active())} storage={storage} />
      }</Show>
    </Show>
  </Show>;
}
