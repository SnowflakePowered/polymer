import { For, Show, createEffect, createMemo, createSignal, onSettled } from "solid-js";
import { useSearchParams } from "@solidjs/router";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { errorMessage, formatBytes } from "@polymer-fe/frontend/format";
import { platformName } from "@polymer-fe/frontend/platform";
import { DEPOTS, useNandStorage } from "@polymer-fe/solid/storage";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementRow } from "./ManagementRow";
import { Screen, ScreenHeader, Button, ConfirmDialog, EmptyState, ErrorState, Progress, Spinner } from "../../ui";
import { useShell } from "../../app/shell-context";
import { TitleDetails, type InstalledTitle } from "./TitleDetails";

export function StoragePage() {
  const shell = useShell();
  const [query] = useSearchParams();
  const [platform, setPlatform] = createSignal(typeof query.platform === "string" ? query.platform : "");
  const [error, setError] = createSignal("");
  const storage = useNandStorage(reason => setError(errorMessage(reason)));
  let page!: HTMLDivElement;
  const [title, setTitle] = createSignal<InstalledTitle>();
  const available = createMemo(() => (storage.volumes() ?? []).filter(volume => volume.platform === platform()));
  const [recover, setRecover] = createSignal<ConsoleStorageVolume>();
  const systems = createMemo(() => storage.platforms());
  createEffect(systems, list => {
    if (!platform() && list.length) setPlatform(list[0]);
  });
  createEffect(available, items => {
    for (const volume of items) {
      if (!storage.inspection(volume.id)) void storage.inspect(volume);
    }
  });
  onSettled(() => {
    if (platform()) void window.Polymer.consolestorage.Storage.supports("nand", platform()).then(supported => {
      if (!supported) setPlatform("");
    }).catch(reason => setError(errorMessage(reason)));
  });

  const pending = () => storage.installsFor(platform()).concat(
    storage.installs().filter(install => available().some(volume => volume.id === install.subject.storage) && install.subject.platform !== platform()),
  );
  const back = () => {
    if (!document.activeElement?.closest(".horizon-settings-panel")) return shell.leavePage();
    page.querySelector<HTMLElement>(".hz-categories [aria-current=true]")?.focus();
  };
  const systemItems = () => [...new Set([...systems(), ...platform() ? [platform()] : []])].map(value => ({ value, label: platformName(value) }));
  const inspected = () => available().map((volume, index) => ({
    volume,
    nand: volume.label || (available().length === 1 ? "Default NAND" : `NAND ${index + 1}`),
    data: storage.inspection(volume.id),
  }));
  const checking = () => available().length > 0 && inspected().some(item => !item.data);
  const closeTitle = (item: InstalledTitle, removed = false) => {
    setTitle(undefined);
    if (removed) void storage.inspect(item.volume);
    queueMicrotask(() => {
      const row = !removed && page.querySelector<HTMLElement>(`[data-entry="${CSS.escape(item.volume.id + ":" + item.artifact.id)}"]`);
      (row || page.querySelector<HTMLElement>(".hz-categories [aria-current=true]"))?.focus();
    });
  };
  return <><div ref={page} hidden={!!title()} class="horizon-storage-shell"><Screen class="horizon-storage" hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]}
    onAction={action => { if (action.type !== "back") return false; if (!storage.busy()) back(); return true; }}>
    <ScreenHeader title="System Storage" />
    <Show when={shell.model.draft && shell.model.launcher.kind === "error"}><ErrorState message={shell.model.error} /></Show>
    <Show when={error()}><ErrorState message={error()} /></Show>
    <Show when={storage.busy()}><Progress label="Storage operation" /></Show>
    <Show when={storage.volumes() !== null} fallback={<Show when={!error()}><Spinner label="Checking NANDs" /></Show>}>
      <Show when={systemItems().length} fallback={<EmptyState title="No titles installed" description="Drag a title package onto your library to install it." />}>
        <SettingsLayout label="Platforms" autoFocus value={platform()} items={systemItems()} onValueChange={setPlatform}>
          <For each={pending()}>{install => <>
            <p>{install.title} · {install.message ?? "Waiting to install"}</p>
            <Progress label={install.title} completed={install.completed ?? undefined} total={install.total ?? undefined} />
          </>}</For>
          <Show when={!checking()} fallback={<Spinner label="Checking installed titles" />}>
            <For each={inspected()}>{({ volume, nand, data }) =>
              <Show when={data}>{inspection => <>
                <Show when={inspection().dirty}><ErrorState message={`${nand} has uncommitted changes. Recover it before launching or installing contents.`}>
                  <Button disabled={storage.busy()} onClick={() => setRecover(volume)}>Recover NAND…</Button>
                </ErrorState></Show>
                <For each={inspection().artifacts}>{artifact =>
                  <ManagementRow id={`${volume.id}:${artifact.id}`} title={artifact.label} icon={artifact.icons[0]} fallback={artifact.depotType === "system" ? "settings" : "gamepad"}
                    description={[DEPOTS[artifact.depotType], formatBytes(artifact.byteLength), available().length > 1 && nand].filter(Boolean).join(" · ")}
                    onOpen={() => setTitle({ volume, artifact, dirty: inspection().dirty, nand })} />
                }</For>
                <Show when={storage.canBootstrap(platform()) && !inspection().minimal}>
                  <Button disabled={storage.busy() || inspection().dirty} onClick={() => void storage.bootstrap(volume)}>
                    {available().length > 1 ? `Complete setup · ${nand}` : "Complete setup"}
                  </Button>
                </Show>
              </>}</Show>
            }</For>
            <Show when={shell.model.draft?.platform === platform() && inspected().some(item => item.data && !item.data.dirty)}>
              <Button disabled={storage.busy()} onClick={() => shell.launchDraft()}>Continue launch</Button>
            </Show>
            <Show when={!pending().length && inspected().every(item => item.data && !item.data.artifacts.length)}>
              <EmptyState title="No titles installed" description="Drag a title package onto your library to install it." />
            </Show>
          </Show>
        </SettingsLayout>
      </Show>
    </Show>
    <Show when={recover()}>{volume => <ConfirmDialog open pending={storage.busy()} title="Recover NAND?"
      description={`Discard uncommitted changes to ${volume().label || "this NAND"}? Successfully installed contents and separate save profiles are kept.`}
      confirmLabel="Discard changes and recover" onClose={() => setRecover(undefined)}
      onConfirm={() => void storage.recover(volume()).then(() => setRecover(undefined))} />}</Show>
  </Screen></div>
    <Show when={title()} keyed>{item => <TitleDetails title={item} onClose={() => closeTitle(item)} onRemoved={() => closeTitle(item, true)} />}</Show>
  </>;
}
