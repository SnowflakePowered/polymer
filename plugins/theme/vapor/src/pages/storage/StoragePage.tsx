import { For, Show, createEffect, createSignal } from "solid-js";
import { useSearchParams } from "@solidjs/router";
import type { ConsoleStorageVolume, Job, StorageArtifact, StorageRemovalPlan } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { DEPOTS, useNandStorage } from "@polymer-fe/solid/storage";
import { useShell } from "../../app/shell";
import { Button, ConfirmModal, EmptyState, Field, Icon, Modal, Page, PagedSettings, ProgressBar, Throbber } from "../../ui";
import { platformName } from "../library/platform";

function TitleIcon(props: { icon?: string; system?: boolean }) {
  return <Show when={props.icon} fallback={<Icon name={props.system ? "settings" : "controller"} color="#67707b" />}>{icon => <img src={icon()} alt="" />}</Show>;
}

function Volume(props: { volume: ConsoleStorageVolume; installs: Job[]; bootstrap: boolean; storage: ReturnType<typeof useNandStorage> }) {
  const shell = useShell();
  const [plan, setPlan] = createSignal<StorageRemovalPlan>();
  const [recovering, setRecovering] = createSignal(false);
  createEffect(() => props.volume, volume => { void props.storage.inspect(volume); });
  const checked = () => props.storage.inspection(props.volume.id);
  const needsSetup = () => props.bootstrap && checked()?.minimal === false;
  const total = () => (checked()?.artifacts ?? []).reduce((sum, artifact) => sum + artifact.byteLength, 0);
  const remove = async () => {
    const removal = plan();
    if (removal && !removal.affected.length) await props.storage.uninstall(props.volume, removal);
    setPlan(undefined);
  };
  const describe = (artifact: StorageArtifact) => [DEPOTS[artifact.depotType], artifact.version,
    Date.parse(artifact.installed) > 0 && new Date(artifact.installed).toLocaleDateString()].filter(Boolean).join(" · ");
  return <>
    <Show when={checked()?.dirty}><div class="vp-notice"><p>This NAND has uncommitted changes. Recover it before launching or installing content.</p><Button disabled={props.storage.busy()} onClick={() => setRecovering(true)}>Recover NAND</Button></div></Show>
    <Field label={props.volume.label ?? "Internal NAND"} description={`${checked()?.artifacts.length ?? "…"} titles · ${formatBytes(total())}`} icon={<Icon name="storage" />}>
      <Show when={!checked()}><Throbber size="small" /></Show>
    </Field>
    <Show when={needsSetup() || shell.state.draft?.platform === props.volume.platform}><div class="vp-actions">
      <Show when={needsSetup()}><Button disabled={props.storage.busy() || checked()?.dirty} onClick={() => void props.storage.bootstrap(props.volume)}>Complete setup</Button></Show>
      <Show when={shell.state.draft?.platform === props.volume.platform}><Button primary disabled={props.storage.busy() || checked()?.dirty} onClick={() => void shell.launch()}>Continue launch</Button></Show>
    </div></Show>
    <Show when={props.installs.length}><h3 class="vp-section-title">Installing</h3><For each={props.installs}>{install =>
      <Field label={install.title} icon={<TitleIcon icon={install.icon ?? undefined} />} childrenBelow>
        <ProgressBar label={install.message ?? "Waiting to install"} value={install.total ? (install.completed ?? 0) / install.total : undefined} detail={install.total ? `${Math.round((install.completed ?? 0) / install.total * 100)}%` : undefined} />
      </Field>
    }</For></Show>
    <h3 class="vp-section-title">Installed titles</h3>
    <Show when={checked()} fallback={<Throbber />}>{inspected => <Show when={inspected().artifacts.length} fallback={<EmptyState title="No titles installed" body="Drop a title package onto the library to install it." />}>
      <For each={inspected().artifacts}>{artifact => <Field label={artifact.label} description={describe(artifact)} icon={<TitleIcon icon={artifact.icons[0]} system={artifact.depotType === "system"} />}>
        <span class="vp-storage-size">{formatBytes(artifact.byteLength)}</span>
        <Button danger disabled={props.storage.busy() || inspected().dirty} onClick={() => void props.storage.planRemoval(props.volume, [artifact.id]).then(setPlan)}>Uninstall</Button>
      </Field>}</For>
    </Show>}</Show>
    <ConfirmModal open={recovering()} title="Recover NAND?" description={`Discard uncommitted changes to ${props.volume.label ?? platformName(props.volume.platform)}? Installed content and save profiles are kept.`} confirm="Discard and recover" danger
      onClose={() => setRecovering(false)} onConfirm={() => void props.storage.recover(props.volume)} />
    <Modal open={!!plan()} onClose={() => { if (!props.storage.busy()) setPlan(undefined); }} title="Uninstall" description={plan() ? `Remove ${plan()!.requested.join(", ")} from this NAND?` : ""}
      buttons={<><Button danger data-autofocus disabled={props.storage.busy() || !!plan()?.affected.length} onClick={() => void remove()}>Uninstall</Button><Button disabled={props.storage.busy()} onClick={() => setPlan(undefined)}>Cancel</Button></>}>
      <Show when={plan()?.affected.length}>
        <p class="vp-modal-body">These titles depend on it and must be removed too: {plan()!.affected.join(", ")}.</p>
        <div class="vp-actions"><Button disabled={props.storage.busy()} onClick={() => void props.storage.planRemoval(props.volume, [...plan()!.requested, ...plan()!.affected]).then(setPlan)}>Include dependent titles</Button></div>
      </Show>
    </Modal>
  </>;
}

export function StoragePage() {
  const shell = useShell();
  const storage = useNandStorage(shell.fail);
  const [query] = useSearchParams<{ platform?: string }>();
  const [platform, setPlatform] = createSignal(query.platform ?? "");
  const systems = () => [...new Set([...storage.platforms(), ...(platform() ? [platform()] : [])])];
  return <Page class="vp-settings" hints={[{ action: "activate", label: "Select" }, { action: "back", label: "Back" }]} onAction={action => {
    if (action.type !== "back") return false;
    shell.navigate("/");
    return true;
  }}>
    <Show when={storage.volumes()} fallback={<EmptyState title="Checking system storage"><Throbber /></EmptyState>}>
      <Show when={systems().length} fallback={<EmptyState title="No system storage" body="System storage is created when you install a title or set up a console." />}>
        <PagedSettings title="System Storage" active={platform() || systems()[0]} onChange={setPlatform} pages={systems().map(system => ({
          id: system, title: platformName(system), icon: "storage" as const,
          content: () => <Show when={storage.volume(system)} fallback={<EmptyState title="Waiting for installation" body="This system's storage appears when its first install finishes." />}>{volume =>
            <Volume volume={volume()} installs={storage.installsFor(system, volume().id)} bootstrap={storage.canBootstrap(system)} storage={storage} />
          }</Show>,
        }))} />
      </Show>
    </Show>
  </Page>;
}
