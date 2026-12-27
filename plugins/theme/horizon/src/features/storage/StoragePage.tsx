import { For, Show, createMemo, createSignal, onSettled } from "solid-js";
import { createResource } from "@polymer-fe/solid/solid2";
import { useSearchParams } from "@solidjs/router";
import type { ConsoleStorageVolume, Job } from "@polymer-fe/frontend";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementRow } from "./ManagementRow";
import { Screen, ScreenHeader, Button, ConfirmDialog, EmptyState, ErrorState, Progress, Spinner } from "../../ui";
import { useShell } from "../../app/shell-context";
import { TitleDetails, depotTypes, megabytes, type InstalledTitle } from "./TitleDetails";

const installing = (job: Job) => job.kind === "install" && (job.state === "queued" || job.state === "running");

export function StoragePage() {
  const shell = useShell();
  const [query] = useSearchParams();
  const [platforms, setPlatforms] = createSignal<string[]>([]);
  const [platform, setPlatform] = createSignal(typeof query.platform === "string" ? query.platform : "");
  const [loaded, setLoaded] = createSignal(false);
  const [volumes, setVolumes] = createSignal<ConsoleStorageVolume[]>([]);
  let page!: HTMLDivElement;
  const [title, setTitle] = createSignal<InstalledTitle>();
  const available = createMemo(() => volumes().filter(volume => volume.platform === platform()));
  const [recover, setRecover] = createSignal<ConsoleStorageVolume>();
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const api = window.Polymer.consolestorage;
  const [installs, setInstalls] = createSignal<Job[]>([]);
  const systems = createMemo(() => [...new Set([...volumes().map(volume => volume.platform), ...installs().flatMap(install => install.subject.platform ?? [])])]);
  const [inspections] = createResource(available, items => Promise.all(items.map(async (volume, index) => {
    const nand = volume.label || (items.length === 1 ? "Default NAND" : `NAND ${index + 1}`);
    try { return { volume, nand, data: await volume.inspect() }; }
    catch (reason) { return { volume, nand, error: String(reason) }; }
  })));
  const loadVolumes = async () => {
    const items = await api.Storage.list({ kind: "nand" });
    setVolumes(items);
    if (!platform() && systems().length) setPlatform(systems()[0]);
    setLoaded(true);
  };
  const refresh = () => loadVolumes().catch(reason => setError(String(reason)));
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    setBusy(true); setError("");
    try { await action(); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { await refresh(); setBusy(false); }
  };
  onSettled(() => {
    const listener = (event: Event) => {
      const install = (event as CustomEvent<Job>).detail;
      if (install.kind !== "install") return;
      const started = installing(install) && !installs().some(item => item.id === install.id);
      setInstalls(items => [...items.filter(item => item.id !== install.id), ...installing(install) ? [install] : []]);
      if (started || !installing(install)) void refresh();
    };
    window.Polymer.jobs.addEventListener("jobchange", listener);
    void api.platforms().then(items => setPlatforms(items.map(item => item.platform))).catch(reason => setError(String(reason)));
    void (async () => {
      await window.Polymer.jobs.list().then(jobs => setInstalls(jobs.filter(installing))).catch(reason => setError(String(reason)));
      if (platform() && !await api.Storage.supports("nand", platform())) setPlatform("");
      await loadVolumes();
    })().catch(reason => setError(String(reason)));
    return () => window.Polymer.jobs.removeEventListener("jobchange", listener);
  });

  const pending = () => installs().filter(install => install.subject.platform === platform() || available().some(volume => volume.id === install.subject.storage));
  const back = () => {
    if (!document.activeElement?.closest(".horizon-settings-panel")) return shell.leavePage();
    page.querySelector<HTMLElement>(".hz-categories [aria-current=true]")?.focus();
  };
  const systemItems = () => [...new Set([...systems(), ...platform() ? [platform()] : []])].map(value => ({ value, label: window.Polymer.machine(value)?.name ?? value }));
  const closeTitle = (item: InstalledTitle, removed = false) => {
    setTitle(undefined);
    if (removed) void refresh();
    queueMicrotask(() => {
      const row = !removed && page.querySelector<HTMLElement>(`[data-entry="${CSS.escape(item.volume.id + ":" + item.artifact.id)}"]`);
      (row || page.querySelector<HTMLElement>(".hz-categories [aria-current=true]"))?.focus();
    });
  };
  return <><div ref={page} hidden={!!title()} class="horizon-storage-shell"><Screen class="horizon-storage" hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]}
    onAction={action => { if (action.type !== "back") return false; if (!busy()) back(); return true; }}>
    <ScreenHeader title="System Storage" />
    <Show when={shell.model.draft && shell.model.launcher.kind === "error"}><ErrorState message={shell.model.error} /></Show>
    <Show when={error()}><ErrorState message={error()} /></Show>
    <Show when={busy()}><Progress label="Storage operation" /></Show>
    <Show when={loaded()} fallback={<Show when={!error()}><Spinner label="Checking NANDs" /></Show>}>
      <Show when={systemItems().length} fallback={<EmptyState title="No titles installed" description="Drag a title package onto your library to install it." />}>
        <SettingsLayout label="Platforms" autoFocus value={platform()} items={systemItems()} onValueChange={setPlatform}>
          <For each={pending()}>{install => <>
            <p>{install.title} · {install.message ?? "Waiting to install"}</p>
            <Progress label={install.title} completed={install.completed ?? undefined} total={install.total ?? undefined} />
          </>}</For>
          <Show when={!inspections.loading} fallback={<Spinner label="Checking installed titles" />}>
            <For each={inspections()}>{({ volume, nand, data, error }) =>
              <Show when={data} fallback={<ErrorState message={`${nand} · ${error}`} />}>{inspection => <>
                <Show when={inspection().dirty}><ErrorState message={`${nand} has uncommitted changes. Recover it before launching or installing contents.`}>
                  <Button disabled={busy()} onClick={() => setRecover(volume)}>Recover NAND…</Button>
                </ErrorState></Show>
                <For each={inspection().artifacts}>{artifact =>
                  <ManagementRow id={`${volume.id}:${artifact.id}`} title={artifact.label} icon={artifact.icons[0]} fallback={artifact.depotType === "system" ? "settings" : "gamepad"}
                    description={[depotTypes[artifact.depotType], megabytes(artifact.byteLength), available().length > 1 && nand].filter(Boolean).join(" · ")}
                    onOpen={() => setTitle({ volume, artifact, dirty: inspection().dirty, nand })} />
                }</For>
                <Show when={platforms().includes(platform()) && !inspection().minimal}>
                  <Button disabled={busy() || inspection().dirty} onClick={() => void run(() => volume.bootstrap())}>
                    {available().length > 1 ? `Complete setup · ${nand}` : "Complete setup"}
                  </Button>
                </Show>
              </>}</Show>
            }</For>
            <Show when={shell.model.draft?.platform === platform() && inspections()?.some(item => item.data && !item.data.dirty)}>
              <Button disabled={busy()} onClick={() => shell.launchDraft()}>Continue launch</Button>
            </Show>
            <Show when={!pending().length && inspections()?.every(item => item.data && !item.data.artifacts.length)}>
              <EmptyState title="No titles installed" description="Drag a title package onto your library to install it." />
            </Show>
          </Show>
        </SettingsLayout>
      </Show>
    </Show>
    <Show when={recover()}>{volume => <ConfirmDialog open pending={busy()} title="Recover NAND?"
      description={`Discard uncommitted changes to ${volume().label || "this NAND"}? Successfully installed contents and separate save profiles are kept.`}
      confirmLabel="Discard changes and recover" onClose={() => setRecover(undefined)}
      onConfirm={() => void run(async () => { await volume().recover(); setRecover(undefined); })} />}</Show>
  </Screen></div>
    <Show when={title()} keyed>{item => <TitleDetails title={item} onClose={() => closeTitle(item)} onRemoved={() => closeTitle(item, true)} />}</Show>
  </>;
}
