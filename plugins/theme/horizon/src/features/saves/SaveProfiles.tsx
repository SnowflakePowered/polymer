import { For, Show, createContext, createEffect, createMemo, createSignal, useContext, type ParentProps } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { useLocation, useNavigate } from "@solidjs/router";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { errorMessage } from "@polymer-fe/frontend/format";
import { platformName } from "@polymer-fe/frontend/platform";
import { BatteryProfile, SaveLibrary, type SaveEntry } from "@polymer-fe/frontend/saves";
import { ActionRow, ConfirmDialog, Dialog, Select, type MenuAction } from "../../ui";
import { useShell } from "../../app/shell-context";
import { ProfileNameDialog, type NameRequest } from "./SaveDialogs";
import { ProfilePicker, SaveProfile, profileName } from "./ProfilePicker";

function createSaveProfiles() {
  const shell = useShell();
  const location = useLocation();
  const navigate = useNavigate();
  const [picking, setPicking] = createSignal<"open" | "back" | false>(false);
  const [profileId, setProfileId] = createSignal("");
  const [platform, setPlatform] = createSignal<string>();
  const [naming, setNaming] = createSignal<NameRequest | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const active = () => !!picking() || location.pathname === "/saves";
  const [volumes, { refetch: reload, mutate }] = createResource(active, () => SaveLibrary.volumes());
  createEffect(active, enabled => {
    if (enabled) return;
    mutate(undefined);
    setProfileId("");
    setError("");
  });
  const pick = (mode: "open" | "back" = "open") => {
    if (!active()) setPlatform(shell.model.draft?.platform);
    setPicking(mode);
  };
  const cancel = () => {
    if (picking() === "back") shell.leavePage();
    setPicking(false);
  };
  const select = async (profile: SaveProfile) => {
    if (!await run(() => Promise.all(profile.volumes.filter(v => v.kind === "battery").map(v => BatteryProfile.select(v))))) return;
    setProfileId(profile.volumes[0].id);
    if (location.pathname !== "/saves") return navigate("/saves");
    setPicking(false);
    queueMicrotask(() => document.querySelector<HTMLElement>(".horizon-storage .hz-categories [aria-current=true]")?.focus());
  };
  createEffect(() => location.pathname, () => { setPicking(false); }, { defer: true });
  const all = () => volumes.error ? [] : volumes() ?? [];
  const profiles = createMemo(() => SaveProfile.list(all()));
  const current = createMemo(() => profiles().find(profile => profile.volumes.some(item => item.id === profileId())) ?? profiles().find(profile => profile.volumes.some(v => v.kind === "battery" && v.active && v.label !== "Default")) ?? profiles()[0]);
  const editable = createMemo(() => all().filter(item => item.kind !== "battery"));
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return false;
    setBusy(true); setError("");
    try { await action(); return true; }
    catch (reason) { setError(errorMessage(reason)); return false; }
    finally { setBusy(false); }
  };
  const refresh = async (id: string) => {
    await reload();
    setProfileId(id);
  };
  const sources = createMemo(() => [...new Map(all().map(v => [v.platform + ":" + v.kind, v])).values()]);
  const newProfile = (copy?: SaveEntry) => setNaming({
    title: "New profile", label: "", confirm: "Create",
    platforms: copy ? undefined : sources().map(source => {
      const mixed = sources().some(v => v.platform === source.platform && v.kind !== source.kind);
      const suffix = source.kind === "battery" ? " (battery)" : " (memory card)";
      return { value: source.id, label: platformName(source.platform) + (mixed ? suffix : "") };
    }),
    submit: (label, value) => run(async () => {
      const source = copy?.volume ?? sources().find(v => v.id === value);
      if (!source) throw new Error("Select a platform.");
      if (source.kind === "battery") {
        const profile = await BatteryProfile.create(source.platform, label);
        setPlatform(source.platform);
        await refresh(profile.id);
        return;
      }
      const volume = await SaveLibrary.create(source.kind, source.platform, label);
      if (copy) await copy.volume.saves.copyTo(copy.save.id, volume);
      setPlatform(source.platform);
      await refresh(volume.id);
    }),
  });
  return { picking, cancel, pick, select, profiles, current, editable, platform, setPlatform, platformName,
    busy, error, run, refresh, newProfile, naming, setNaming, volumes };
}

const SaveProfilesContext = createContext<ReturnType<typeof createSaveProfiles>>();
export const useSaveProfiles = () => useContext(SaveProfilesContext)!;

export function SaveProfilesProvider(props: ParentProps) {
  const state = createSaveProfiles();
  const { picking, cancel, select, profiles, current, editable, platform, platformName,
    busy, error, run, refresh, newProfile, naming, setNaming, volumes } = state;
  const [targetId, setTargetId] = createSignal("");
  const [menu, setMenu] = createSignal<"profile" | "deleteProfile" | null>(null);
  const targets = () => profiles().find(profile => profile.volumes.some(item => item.id === targetId()))?.volumes.filter(v => v.kind !== "battery") ?? [];
  const target = () => targets().find(item => item.id === targetId());
  const focusTarget = () => document.querySelector<HTMLElement>(picking()
    ? ".horizon-profile-list [data-input-default]" : ".horizon-storage .hz-categories [aria-current=true]");
  const profileActions = (volume: ConsoleStorageVolume): MenuAction[] => [
    { label: "Rename…", run: () => setNaming({ title: "Rename profile", label: profileName(volume), confirm: "Rename", submit: label => run(async () => { await volume.setLabel(label); await refresh(volume.id); }) }) },
    { label: "Duplicate…", run: () => setNaming({ title: "Duplicate profile", label: `${profileName(volume)} copy`, confirm: "Duplicate", submit: label => run(async () => refresh((await volume.fork(label)).id)) }) },
    { label: "Delete…", danger: true, disabled: editable().filter(item => item.platform === volume.platform && item.kind === volume.kind).length < 2, run: () => setMenu("deleteProfile") },
  ];

  return <SaveProfilesContext value={state}>
    {props.children}
    <Show when={picking()}>
      <ProfilePicker profiles={profiles()} selected={current()} error={error() || (volumes.error ? String(volumes.error) : "")}
        loading={volumes.loading} canAdd={!!volumes()?.length} onAdd={() => newProfile()} onOptions={choice => {
          const choices = choice.volumes.filter(v => v.kind !== "battery");
          setTargetId((choices.find(volume => volume.platform === platform()) ?? choices[0]).id);
          setMenu("profile");
        }}
        onBack={cancel} onSelect={select} />
    </Show>
    <Show when={picking() && target()}>{volume => <>
      <Dialog open={menu() === "profile"} title={profileName(volume())} returnFocus={focusTarget} onOpenChange={open => { if (!open) setMenu(null); }}>
        <Show when={targets().length > 1} fallback={<p>{platformName(volume().platform)}</p>}>
          <Select label="Platform" value={targetId()} items={targets().map(item => ({ value: item.id, label: platformName(item.platform) }))} onValueChange={id => { if (id) setTargetId(id); }} />
        </Show>
        <For each={profileActions(volume())}>{action => <ActionRow appearance={action.danger ? "danger" : "secondary"} disabled={action.disabled} onClick={() => { setMenu(null); action.run(); }}>{action.label}</ActionRow>}</For>
      </Dialog>
      <ConfirmDialog open={menu() === "deleteProfile"} pending={busy()} title={`Delete ${profileName(volume())}?`} description={`All saves and checkpoints in this profile on ${platformName(volume().platform)} are permanently removed.`} confirmLabel="Delete profile" returnFocus={focusTarget} onClose={() => setMenu(null)} onConfirm={() => void run(async () => { await volume().delete(); setMenu(null); await refresh(""); })} />
    </>}</Show>
    <Show when={naming()}><ProfileNameDialog request={naming()} pending={busy()} returnFocus={focusTarget} onClose={() => setNaming(null)} /></Show>
  </SaveProfilesContext>;
}
