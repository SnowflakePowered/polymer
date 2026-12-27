import { For, Show, createMemo, createResource, createSignal } from "solid-js";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { SaveLibrary, type SaveEntry } from "@polymer-fe/frontend/saves";
import { Screen, ScreenHeader, ActionDialog, ActionRow, ConfirmDialog, Dialog, EmptyState, ErrorState, Select, Spinner, type MenuAction } from "../../ui";
import { useShell } from "../../app/shell-context";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementRow } from "../storage/ManagementRow";
import { ProfileNameDialog, type NameRequest } from "./SaveDialogs";
import { Checkpoints, saveSize, saveTime } from "./Checkpoints";
import { ProfileAvatar, ProfilePicker, SaveProfile, profileName } from "./ProfilePicker";

type Menu = "profile" | "fork" | "deleteSave" | "deleteProfile";

export function SavesPage() {
  const shell = useShell();
  const [volumes, { refetch: reload }] = createResource(() => SaveLibrary.volumes());
  const [platform, setPlatform] = createSignal(shell.model.draft?.platform);
  const [profileId, setProfileId] = createSignal("");
  const [targetId, setTargetId] = createSignal("");
  const [opened, setOpened] = createSignal(false);
  const [saveKey, setSaveKey] = createSignal("");
  const [menu, setMenu] = createSignal<Menu | null>(null);
  const [naming, setNaming] = createSignal<NameRequest | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  let page!: HTMLDivElement;

  const all = () => volumes.error ? [] : volumes() ?? [];
  const profiles = createMemo(() => SaveProfile.list(all()));
  const current = createMemo(() => profiles().find(profile => profile.volumes.some(item => item.id === profileId())) ?? profiles()[0]);
  const platformName = (value: string) => window.Polymer.machine(value)?.name ?? value;
  const systems = createMemo(() => [...new Set(current()?.volumes.map(item => item.platform))].map(value => ({ value, label: platformName(value) })));
  const system = () => systems().find(item => item.value === platform()) ?? systems()[0];
  const sources = createMemo(() => opened() && current()?.volumes.filter(item => item.platform === system()?.value));
  const [saves, { refetch: relist }] = createResource(sources, async source => {
    await new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    return source === sources() ? SaveLibrary.entries(source) : [];
  });
  const entry = () => saveKey() && !saves.error ? saves()?.find(item => item.key === saveKey()) : undefined;
  const editable = createMemo(() => all().filter(item => item.kind !== "battery"));
  const targets = () => current()?.volumes ?? [];
  const target = () => targets().find(item => item.id === targetId());
  const focusTarget = () => opened() ? page.querySelector<HTMLElement>(".hz-categories [aria-current=true]")
    : document.querySelector<HTMLElement>(".horizon-profile-list [data-input-default]");
  const back = () => {
    if (saveKey()) {
      const key = saveKey();
      setSaveKey("");
      queueMicrotask(() => page.querySelector<HTMLElement>(`[data-entry="${CSS.escape(key)}"]`)?.focus());
    } else if (document.activeElement?.closest(".horizon-entry")) focusTarget()?.focus();
    else if (opened()) setOpened(false);
    else shell.leavePage();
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
  const newProfile = (copy?: SaveEntry) => setNaming({
    title: "New profile", label: "", confirm: "Create",
    platforms: copy ? undefined : [...new Set(editable().map(volume => volume.platform))].map(value => ({ value, label: platformName(value) })),
    submit: (label, value) => run(async () => {
      const source = copy?.volume ?? editable().find(volume => volume.platform === value);
      if (!source || (source.kind !== "memoryCard" && source.kind !== "saveRepo")) return;
      const volume = await window.Polymer.consolestorage.Storage.create(source.kind, source.platform, { label });
      if (copy) await copy.volume.saves.copyTo(copy.save.id, volume);
      setPlatform(source.platform);
      await refresh(volume.id);
    }),
  });
  const profileActions = (volume: ConsoleStorageVolume): MenuAction[] => [
    { label: "Rename…", run: () => setNaming({ title: "Rename profile", label: profileName(volume), confirm: "Rename", submit: label => run(async () => { await volume.setLabel(label); await refresh(volume.id); }) }) },
    { label: "Duplicate…", run: () => setNaming({ title: "Duplicate profile", label: `${profileName(volume)} copy`, confirm: "Duplicate", submit: label => run(async () => refresh((await volume.fork(label)).id)) }) },
    { label: "Delete…", danger: true, disabled: editable().filter(item => item.platform === volume.platform && item.kind === volume.kind).length < 2, run: () => setMenu("deleteProfile") },
  ];
  const forkActions = (item: SaveEntry): MenuAction[] => [
    ...editable().filter(volume => volume.platform === item.volume.platform && volume.kind === item.volume.kind && volume.id !== item.volume.id).map(volume => ({
      label: profileName(volume), run: () => void run(async () => { await item.volume.saves.copyTo(item.save.id, volume); await refresh(volume.id); }),
    })),
    { label: "+ New profile", run: () => newProfile(item) },
  ];

  return <div ref={page} class="horizon-storage-shell"><Screen class="horizon-storage"
    hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]} onAction={action => {
      if (action.type !== "back") return false;
      if (!busy()) back();
      return true;
    }}>
    <Show when={volumes.error || (error() && opened())}><ErrorState message={error() || String(volumes.error)} /></Show>
    <Show when={entry()} fallback={<>
      <ScreenHeader title="Save Data">
        <Show when={opened() && current()}>{profile => <button type="button" class="horizon-profile" data-select-ring onClick={() => setOpened(false)}>
          <span>{profile().name}</span><ProfileAvatar profile={profile()} />
        </button>}</Show>
      </ScreenHeader>
      <Show when={!volumes.loading || volumes.error || volumes()} fallback={<Spinner label="Loading save data" />}>
        <Show when={current()} fallback={<EmptyState title="No save data" description="Saves appear here after you play a game." />}>{profile =>
          <Show when={opened()} fallback={<ProfilePicker profiles={profiles()} selected={profile()} error={error()} canAdd={!!editable().length}
            onAdd={() => newProfile()} onOptions={choice => {
              setProfileId(choice.volumes[0].id);
              setTargetId((choice.volumes.find(volume => volume.platform === platform()) ?? choice.volumes[0]).id);
              setMenu("profile");
            }}
            onBack={shell.leavePage} onSelect={choice => { setProfileId(choice.volumes[0].id); setOpened(true); }} />}>
            <SettingsLayout label="Platforms" value={system().value} items={systems()} autoFocus onValueChange={setPlatform}>
              <Show when={!saves.error} fallback={<ErrorState message={String(saves.error)} />}>
                <Show when={!saves.loading} fallback={<Spinner label="Loading saves" />}>
                  <For each={saves()} fallback={<EmptyState title="No saves" description={`${profile().name} has no saves yet.`} />}>{item =>
                    <ManagementRow id={item.key} title={item.save.title} icon={item.save.icon} fallback="saves"
                      description={`${saveTime(item.save.modified)} · ${saveSize(item.save.byteLength)}`} onOpen={() => setSaveKey(item.key)} />
                  }</For>
                </Show>
              </Show>
            </SettingsLayout>
          </Show>
        }</Show>
      </Show>
    </>}>{item => <>
      <Checkpoints entry={item()} pending={busy()} profile={profileName(item().volume)}
        onFork={() => setMenu("fork")} onDelete={() => setMenu("deleteSave")}
        onRestore={commit => run(async () => { await item().volume.saves.restore(item().save.id, commit); await relist(); })} />
      <ActionDialog open={menu() === "fork"} title={`Copy ${item().save.title} to…`} actions={forkActions(item())} onClose={() => setMenu(null)} />
      <ConfirmDialog open={menu() === "deleteSave"} pending={busy()} title={`Delete ${item().save.title}?`} description="The save is removed from this profile. Its checkpoints are kept." confirmLabel="Delete save" onClose={() => setMenu(null)} onConfirm={() => void run(async () => { await item().volume.saves.delete(item().save.id); setMenu(null); setSaveKey(""); await relist(); })} />
    </>}</Show>
    <Show when={target()}>{volume => <>
      <Dialog open={menu() === "profile"} title={profileName(volume())} returnFocus={focusTarget} onOpenChange={open => { if (!open) setMenu(null); }}>
        <Show when={targets().length > 1} fallback={<p>{platformName(volume().platform)}</p>}>
          <Select label="Platform" value={targetId()} items={targets().map(item => ({ value: item.id, label: platformName(item.platform) }))} onValueChange={id => { if (id) setTargetId(id); }} />
        </Show>
        <For each={profileActions(volume())}>{action => <ActionRow appearance={action.danger ? "danger" : "secondary"} disabled={action.disabled} onClick={() => { setMenu(null); action.run(); }}>{action.label}</ActionRow>}</For>
      </Dialog>
      <ConfirmDialog open={menu() === "deleteProfile"} pending={busy()} title={`Delete ${profileName(volume())}?`} description={`All saves and checkpoints in this profile on ${platformName(volume().platform)} are permanently removed.`} confirmLabel="Delete profile" returnFocus={focusTarget} onClose={() => setMenu(null)} onConfirm={() => void run(async () => { await volume().delete(); setMenu(null); await refresh(""); })} />
    </>}</Show>
    <ProfileNameDialog request={naming()} pending={busy()} returnFocus={focusTarget} onClose={() => setNaming(null)} />
  </Screen></div>;
}
