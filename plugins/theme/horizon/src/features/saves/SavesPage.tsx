import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/solid2";
import { SaveLibrary, type SaveEntry } from "@polymer-fe/frontend/saves";
import { Screen, ScreenHeader, ActionDialog, ConfirmDialog, EmptyState, ErrorState, Spinner, type MenuAction } from "../../ui";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementRow } from "../storage/ManagementRow";
import { Checkpoints, saveSize, saveTime } from "./Checkpoints";
import { ProfileAvatar, profileName } from "./ProfilePicker";
import { useSaveProfiles } from "./SaveProfiles";

export function SavesPage() {
  const { current, platform, setPlatform, platformName, editable, pick, busy, error, run, refresh, newProfile, volumes } = useSaveProfiles();
  const [saveKey, setSaveKey] = createSignal("");
  const [menu, setMenu] = createSignal<"fork" | "deleteSave" | null>(null);
  let page!: HTMLDivElement;
  createEffect(current, () => { setSaveKey(""); }, { defer: true });
  const systems = createMemo(() => [...new Set(current()?.volumes.map(item => item.platform))].map(value => ({ value, label: platformName(value) })));
  const system = () => systems().find(item => item.value === platform()) ?? systems()[0];
  const sources = createMemo(() => current()?.volumes.filter(item => item.platform === system()?.value));
  const [saves, { refetch: relist }] = createResource(sources, async source => {
    await new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
    return source === sources() ? SaveLibrary.entries(source) : [];
  });
  const entry = () => saveKey() && !saves.error ? saves()?.find(item => item.key === saveKey()) : undefined;
  const back = () => {
    if (saveKey()) {
      const key = saveKey();
      setSaveKey("");
      queueMicrotask(() => page.querySelector<HTMLElement>(`[data-entry="${CSS.escape(key)}"]`)?.focus());
    } else if (document.activeElement?.closest(".horizon-entry")) page.querySelector<HTMLElement>(".hz-categories [aria-current=true]")?.focus();
    else pick("back");
  };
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
    <Show when={volumes.error || error()}><ErrorState message={error() || String(volumes.error)} /></Show>
    <Show when={entry()} fallback={<>
      <ScreenHeader title="Save Data">
        <Show when={current()}>{profile => <button type="button" class="horizon-profile" data-select-ring onClick={() => pick()}>
          <span>{profile().name}</span><ProfileAvatar profile={profile()} />
        </button>}</Show>
      </ScreenHeader>
      <Show when={!volumes.loading || volumes.error || volumes()} fallback={<Spinner label="Loading save data" />}>
        <Show when={current()} fallback={<EmptyState title="No save data" description="Saves appear here after you play a game." />}>{profile =>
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
        }</Show>
      </Show>
    </>}>{item => <>
      <Checkpoints entry={item()} pending={busy()} profile={profileName(item().volume)}
        onFork={() => setMenu("fork")} onDelete={() => setMenu("deleteSave")}
        onRestore={commit => run(async () => { await item().volume.saves.restore(item().save.id, commit); await relist(); })} />
      <ActionDialog open={menu() === "fork"} title={`Copy ${item().save.title} to…`} actions={forkActions(item())} onClose={() => setMenu(null)} />
      <ConfirmDialog open={menu() === "deleteSave"} pending={busy()} title={`Delete ${item().save.title}?`} description="The save is removed from this profile. Its checkpoints are kept." confirmLabel="Delete save" onClose={() => setMenu(null)} onConfirm={() => void run(async () => { await item().volume.saves.delete(item().save.id); setMenu(null); setSaveKey(""); await relist(); })} />
    </>}</Show>
  </Screen></div>;
}
