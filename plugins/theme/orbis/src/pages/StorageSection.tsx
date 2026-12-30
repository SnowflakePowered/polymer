import { For, Show, createSignal } from "solid-js";
import type { ConsoleStorageVolume, Job, StorageArtifact, StorageRemovalPlan } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { platformName } from "@polymer-fe/frontend/platform";
import { DEPOTS, useNandStorage } from "@polymer-fe/solid/storage";
import { useShell } from "../app/shell";
import { ContentEntry } from "./ContentEntry";
import { ActionButton, Dialog, Progress, Row } from "../ui/controls";

const describe = (artifact: StorageArtifact) => [DEPOTS[artifact.depotType], artifact.version].filter(Boolean).join(" · ");

export function StorageSection(props: { volume: ConsoleStorageVolume; installs: Job[]; bootstrap: boolean; storage: ReturnType<typeof useNandStorage> }) {
  const shell = useShell();
  const [selected, setSelected] = createSignal<StorageArtifact>();
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [recovering, setRecovering] = createSignal(false);
  const checked = () => props.storage.inspection(props.volume.id);
  const total = () => (checked()?.artifacts ?? []).reduce((sum, artifact) => sum + artifact.byteLength, 0);
  const launching = () => {
    const draft = shell.state.draft;
    return draft?.platform === props.volume.platform ? { path: draft.path, name: draft.name, platform: draft.platform, emulator: draft.selectedEmulator } : undefined;
  };
  const summary = () => `${checked()?.artifacts.length ?? "…"} title${checked()?.artifacts.length === 1 ? "" : "s"} · ${formatBytes(total())}`;
  return <>
    <Show when={checked()?.dirty}><Row icon="refresh" caption="Uncommitted changes" label="Recover this storage before launching or installing.">
      <ActionButton tone="yellow" label="Recover" focusable onClick={() => setRecovering(true)} />
    </Row></Show>
    <Row icon="storage" caption={summary()} label={props.volume.label ?? "Internal storage"}>
      <Show when={props.bootstrap && checked()?.minimal === false}><ActionButton tone="cyan" label="Complete setup" focusable onClick={() => void props.storage.bootstrap(props.volume)} /></Show>
      <Show when={launching()}><ActionButton tone="green" label="Continue launch" focusable onClick={() => void shell.start(launching()!)} /></Show>
    </Row>
    <For each={props.installs}>{install => <div class="ob-row">
      <Show when={install.icon} fallback={<span class="ob-row-banner" />}>{icon => <img class="ob-row-banner" src={icon()} alt="" />}</Show>
      <div class="ob-row-text"><small>{install.message ?? "Waiting to install"}</small><span>{install.title}</span>
        <Progress value={install.total ? (install.completed ?? 0) / install.total : 0} />
      </div>
    </div>}</For>
    <h2 class="ob-heading">Installed titles</h2>
    <Show when={checked()} fallback={<Row icon="storage" busy label="Checking storage…" />}>{inspected =>
      <Show when={inspected().artifacts.length} fallback={<Row icon="storage" label="No titles installed" />}>
        <For each={inspected().artifacts}>{artifact =>
          <ContentEntry title={artifact.label} caption={describe(artifact)} bytes={artifact.byteLength} image={artifact.icons[0]}
            icon={artifact.depotType === "system" ? "settings" : "gamepad"} open={() => setSelected(artifact)} />
        }</For>
      </Show>
    }</Show>
    <Show when={selected()} keyed>{artifact =>
      <Dialog open title={artifact.label} onClose={() => setSelected(undefined)} buttons={<>
        <ActionButton tone="gray" label="Close" focusable data-autofocus onClick={() => setSelected(undefined)} />
        <ActionButton tone="red" label="Uninstall" focusable onClick={() => {
          setSelected(undefined);
          void props.storage.planRemoval(props.volume, [artifact.id]).then(setPlan);
        }} />
      </>}>
        <p>{describe(artifact)}</p>
        <p>{artifact.id}</p>
        <p>{formatBytes(artifact.byteLength)}</p>
      </Dialog>
    }</Show>
    <Dialog open={recovering()} title="Recover storage?" onClose={() => setRecovering(false)} buttons={<>
      <ActionButton tone="gray" label="Cancel" focusable data-autofocus onClick={() => setRecovering(false)} />
      <ActionButton tone="yellow" label="Recover" focusable onClick={() => { setRecovering(false); void props.storage.recover(props.volume); }} />
    </>}><p>Discard uncommitted changes to {props.volume.label ?? platformName(props.volume.platform)}? Installed titles and saves are kept.</p></Dialog>
    <Dialog open={!!plan()} title="Uninstall" onClose={() => { if (!props.storage.busy()) setPlan(undefined); }} buttons={<>
      <ActionButton tone="gray" label="Cancel" focusable data-autofocus onClick={() => setPlan(undefined)} />
      <Show when={plan()?.affected.length} fallback={<ActionButton tone="red" label="Uninstall" focusable onClick={() => { const removal = plan()!; setPlan(undefined); void props.storage.uninstall(props.volume, removal); }} />}>
        <ActionButton tone="red" label="Include dependents" focusable onClick={() => void props.storage.planRemoval(props.volume, [...plan()!.requested, ...plan()!.affected]).then(setPlan)} />
      </Show>
    </>}>
      <p>Remove {plan()?.requested.join(", ")} from this storage?</p>
      <Show when={plan()?.affected.length}><p>These titles depend on it and must be removed too: {plan()!.affected.join(", ")}.</p></Show>
    </Dialog>
  </>;
}
