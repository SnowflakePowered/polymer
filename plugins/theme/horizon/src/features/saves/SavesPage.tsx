import { For, Show, createMemo, createResource, createSignal } from "solid-js";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { SaveLibrary, type SaveEntry } from "@polymer-fe/frontend/saves";
import { Screen, ScreenHeader, ActionDialog, ConfirmDialog, EmptyState, ErrorState, Spinner, useNavigation, type MenuAction } from "../../ui";
import { useShell } from "../../app/shell-context";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementRow } from "../storage/ManagementRow";
import { ProfileNameDialog, type NameRequest } from "./SaveDialogs";
import { Checkpoints, saveSize, saveTime } from "./Checkpoints";
import { ProfileAvatar, ProfilePicker, profileName } from "./ProfilePicker";

type Menu = "profile" | "fork" | "deleteSave" | "deleteProfile";

export function SavesPage() {
  const shell = useShell();
  const navigation = useNavigation();
  const [volumes, { refetch: reload }] = createResource(() => SaveLibrary.volumes());
  const [platform, setPlatform] = createSignal(shell.model.draft?.platform);
  const [profileId, setProfileId] = createSignal("");
  const [opened, setOpened] = createSignal(false);
  const [saveKey, setSaveKey] = createSignal("");
  const [menu, setMenu] = createSignal<Menu | null>(null);
  const [naming, setNaming] = createSignal<NameRequest | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  let page!: HTMLDivElement;

  const systems = createMemo(() => [...new Set((volumes.error ? [] : volumes() ?? []).map(item => item.platform))]
    .map(value => ({ value, label: window.Polymer.machine(value)?.name ?? value })));
  const system = () => systems().find(item => item.value === platform()) ?? systems()[0];
  const available = createMemo(() => (volumes.error ? [] : volumes() ?? []).filter(item => item.platform === system()?.value));
  const profiles = createMemo(() => available().filter(item => item.kind !== "battery"));
  const batteries = createMemo(() => available().filter(item => item.kind === "battery"));
  const choices = createMemo(() => [...profiles(), ...batteries().slice(0, 1)]);
  const current = () => choices().find(item => item.id === profileId()) ?? choices()[0];
  const editable = () => current()?.kind !== "battery" && current();
  const sources = createMemo(() => opened() && current() && (editable() ? [current()] : batteries()));
  const [saves, { refetch: relist }] = createResource(sources, source => SaveLibrary.entries(source));
  const entry = () => saveKey() && !saves.error ? saves()?.find(item => item.key === saveKey()) : undefined;
  const focusTarget = () => {
    const target = profileId() ? `[data-profile="${CSS.escape(profileId())}"]` : ".horizon-add-profile";
    return page.querySelector<HTMLElement>(opened() ? `[data-entry="${CSS.escape(saveKey())}"]` : target)
      ?? page.querySelector<HTMLElement>(".hz-categories [aria-current=true]");
  };
  const back = () => {
    if (saveKey()) {
      const key = saveKey();
      setSaveKey("");
      queueMicrotask(() => page.querySelector<HTMLElement>(`[data-entry="${CSS.escape(key)}"]`)?.focus());
    } else if (opened()) {
      setOpened(false);
      queueMicrotask(() => focusTarget()?.focus());
    } else shell.leavePage();
  };
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return false;
    setBusy(true); setError("");
    try { await action(); return true; }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); return false; }
    finally { setBusy(false); }
  };
  const refresh = async (id: string) => {
    setSaveKey("");
    setProfileId(id);
    await reload();
  };
  const newProfile = (source: ConsoleStorageVolume, copy?: SaveEntry) => setNaming({
    title: "New profile", label: "", confirm: "Create",
    submit: label => run(async () => {
      if (source.kind !== "memoryCard" && source.kind !== "saveRepo") return;
      const volume = await window.Polymer.consolestorage.Storage.create(source.kind, source.platform, { label });
      if (copy) await copy.volume.saves.copyTo(copy.save.id, volume);
      await refresh(volume.id);
    }),
  });
  const profileActions = (volume: ConsoleStorageVolume): MenuAction[] => [
    { label: "Rename…", run: () => setNaming({ title: "Rename profile", label: profileName(volume), confirm: "Rename", submit: label => run(async () => { await volume.setLabel(label); await refresh(volume.id); }) }) },
    { label: "Duplicate…", run: () => setNaming({ title: "Duplicate profile", label: `${profileName(volume)} copy`, confirm: "Duplicate", submit: label => run(async () => refresh((await volume.fork(label)).id)) }) },
    { label: "Delete…", danger: true, disabled: profiles().filter(item => item.kind === volume.kind).length < 2, run: () => setMenu("deleteProfile") },
  ];
  const forkActions = (item: SaveEntry): MenuAction[] => [
    ...profiles().filter(volume => volume.kind === item.volume.kind && volume.id !== item.volume.id).map(volume => ({
      label: profileName(volume), run: () => void run(async () => { await item.volume.saves.copyTo(item.save.id, volume); await refresh(volume.id); }),
    })),
    { label: "+ New profile", run: () => newProfile(item.volume, item) },
  ];
  const add = () => newProfile(editable() || profiles()[0]);
  const hints = () => [
    ...!opened() && profiles().length && navigation.origin() === "controller" ? [{ action: "confirm" as const, label: "Add profile" }] : [],
    ...!saveKey() && profileId() && editable() ? [{ action: "details" as const, label: "Options" }] : [],
    { action: "back" as const, label: "Back" }, { action: "activate" as const, label: "OK" },
  ];

  return <div ref={page} class="horizon-storage-shell"><Screen class="horizon-storage" hints={hints()} onAction={action => {
    if (action.type === "back") { if (!busy()) back(); return true; }
    if (saveKey() || busy()) return false;
    if (action.type === "confirm" && !opened() && profiles().length) { add(); return true; }
    if (action.type === "details" && profileId() && editable()) { setMenu("profile"); return true; }
    return false;
  }}>
    <Show when={error() || volumes.error}><ErrorState message={error() || String(volumes.error)} /></Show>
    <Show when={entry()} fallback={<>
      <ScreenHeader title="Save Data">
        <Show when={opened() && current()}>{volume => <button type="button" class="horizon-profile" data-select-ring onClick={back}>
          <span>{profileName(volume())}</span><ProfileAvatar volume={volume()} />
        </button>}</Show>
      </ScreenHeader>
      <Show when={!volumes.loading || volumes.error || volumes()} fallback={<Spinner label="Loading save data" />}>
        <Show when={systems().length} fallback={<EmptyState title="No save data" description="Saves appear here after you play a game." />}>
          <SettingsLayout label="Systems" value={system().value} items={systems()} autoFocus onValueChange={value => {
            if (value === system().value) return;
            setOpened(false); setProfileId(""); setPlatform(value);
          }}>
            <Show when={opened()} fallback={<ProfilePicker profiles={choices()} canAdd={!!profiles().length} onFocus={setProfileId} onSelect={id => {
              setProfileId(id); setOpened(true);
              queueMicrotask(() => page.querySelector<HTMLElement>(".hz-categories [aria-current=true]")?.focus());
            }} onAdd={add} />}>
              <Show when={!saves.error} fallback={<ErrorState message={String(saves.error)} />}>
                <Show when={!saves.loading} fallback={<Spinner label="Loading saves" />}>
                  <For each={saves()} fallback={<EmptyState title="No saves" description={`${profileName(current())} has no saves yet.`} />}>{item =>
                    <ManagementRow id={item.key} title={item.save.title} icon={item.save.icon} fallback="saves"
                      description={`${saveTime(item.save.modified)} · ${saveSize(item.save.byteLength)}`} onOpen={() => setSaveKey(item.key)} />
                  }</For>
                </Show>
              </Show>
            </Show>
          </SettingsLayout>
        </Show>
      </Show>
    </>}>{item => <>
      <Checkpoints entry={item()} pending={busy()} profile={profileName(item().volume)}
        onFork={() => setMenu("fork")} onDelete={() => setMenu("deleteSave")}
        onRestore={commit => run(async () => { await item().volume.saves.restore(item().save.id, commit); await relist(); })} />
      <ActionDialog open={menu() === "fork"} title={`Copy ${item().save.title} to…`} actions={forkActions(item())} onClose={() => setMenu(null)} />
      <ConfirmDialog open={menu() === "deleteSave"} pending={busy()} title={`Delete ${item().save.title}?`} description="The save is removed from this profile. Its checkpoints are kept." confirmLabel="Delete save" onClose={() => setMenu(null)} onConfirm={() => void run(async () => { await item().volume.saves.delete(item().save.id); setMenu(null); setSaveKey(""); await relist(); })} />
    </>}</Show>
    <Show when={editable()}>{volume => <>
      <ActionDialog open={menu() === "profile"} title={profileName(volume())} actions={profileActions(volume())} returnFocus={focusTarget} onClose={() => setMenu(value => value === "profile" ? null : value)} />
      <ConfirmDialog open={menu() === "deleteProfile"} pending={busy()} title={`Delete ${profileName(volume())}?`} description="All saves and checkpoints in this profile are permanently removed." confirmLabel="Delete profile" returnFocus={focusTarget} onClose={() => setMenu(null)} onConfirm={() => void run(async () => { await volume().delete(); setMenu(null); setOpened(false); await refresh(""); })} />
    </>}</Show>
    <ProfileNameDialog request={naming()} pending={busy()} returnFocus={focusTarget} onClose={() => setNaming(null)} />
  </Screen></div>;
}
