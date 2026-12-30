import { For, Show, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { StorageSave } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { BatteryProfile, SaveLibrary, SAVE_OPERATIONS, type SaveEntry as Entry } from "@polymer-fe/frontend/saves";
import { platformName, useShell } from "../app/shell";
import { SaveProfiles, type Profile } from "../app/saveProfiles";
import { SaveProfileStrip } from "../ui/SaveProfileStrip";
import { ActionButton, Dialog, OptionStrip, Row } from "../ui/controls";

const when = (timestamp: string) => new Date(timestamp).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });

function Checkpoints(props: { entry: Entry | null; run(action: () => Promise<unknown>): Promise<void>; onClose(): void }) {
  const [history, { refetch }] = createResource(() => props.entry ?? false, entry => SaveLibrary.history(entry.volume, entry.save.id));
  return <Dialog open={!!props.entry} title={`Checkpoints · ${props.entry?.save.title ?? ""}`} onClose={props.onClose} buttons={<ActionButton tone="gray" label="Close" data-autofocus focusable onClick={props.onClose} />}>
    <p>Restoring keeps the current save as a checkpoint.</p>
    <For each={history()}>{(commit, index) => <Row icon="save" caption={index() === 0 ? "Current" : SAVE_OPERATIONS[commit.operation]} label={when(commit.timestamp)}>
      <Show when={index() > 0}><ActionButton tone="cyan" label="Restore" focusable onClick={() => void props.run(async () => { await props.entry!.volume.saves.restore(props.entry!.save.id, commit.id); await refetch(); })} /></Show>
    </Row>}</For>
  </Dialog>;
}

export function SavesSection() {
  const shell = useShell();
  const [volumes, { mutate }] = createResource(() => SaveLibrary.volumes());
  const platforms = createMemo(() => [...new Set((volumes() ?? []).map(volume => volume.platform))]);
  const [chosenPlatform, setPlatform] = createSignal("");
  const platform = () => platforms().includes(chosenPlatform()) ? chosenPlatform() : platforms()[0] ?? "";
  const profiles = createMemo<Profile[]>(() => SaveProfiles.choices(volumes() ?? [], platform()));
  const [chosenProfile, setProfile] = createSignal<string>();
  const profile = createMemo(() => profiles().find(item => item.volumes[0].id === chosenProfile()) ?? profiles().find(item => item.volumes.some(v => v.kind === "battery" && v.active)) ?? profiles()[0]);
  const [saves, { refetch }] = createResource(profile, selected => SaveLibrary.entries(selected.volumes));
  const [checkpoints, setCheckpoints] = createSignal<Entry | null>(null);
  const [copying, setCopying] = createSignal<Entry | null>(null);
  const [deleting, setDeleting] = createSignal<Entry | null>(null);
  const [busy, setBusy] = createSignal(false);
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    setBusy(true);
    try { await action(); await refetch(); } catch (error) { shell.fail(error); } finally { setBusy(false); }
  };
  const targets = (entry: Entry) => profiles().map(item => item.volumes[0]).filter(volume => volume.kind !== "battery").filter(volume => volume.kind === entry.volume.kind && volume.id !== entry.volume.id);
  const describe = (save: StorageSave) => [formatBytes(save.byteLength), when(save.modified), `${save.versions} checkpoint${save.versions === 1 ? "" : "s"}`].join(" · ");
  return <Show when={volumes()} fallback={<Row icon="save" label={volumes.error?.message ?? "Loading profiles…"} />}>
    <Show when={platforms().length} fallback={<Row icon="save" label="Saves appear here after you play a game." />}>
      <OptionStrip label="System" value={platform()} options={platforms().map(value => ({ value, label: platformName(value) }))} onChange={value => { setPlatform(value); setProfile(undefined); }} />
      <SaveProfileStrip label="Profile" platform={platform()} options={profiles()} value={profile()} onChange={item => {
        const volume = item.volumes[0];
        if (volume.kind === "battery") void BatteryProfile.select(volume).then(() => setProfile(volume.id), shell.fail);
        else setProfile(volume.id);
      }}
        onCreate={({ volumes, id }) => { mutate(volumes); setProfile(id); }} />
      <Show when={saves.state === "ready" && saves()?.length} fallback={<Row icon="save" label={saves.error?.message ?? (saves.loading ? "Loading saves…" : "No saves yet.")} />}>
        <For each={saves()}>{entry => <Row icon="save" image={entry.save.icon} caption={describe(entry.save)} label={entry.save.title}>
          <ActionButton tone="cyan" label="Checkpoints" focusable onClick={() => setCheckpoints(entry)} />
          <Show when={entry.volume.kind !== "battery" && targets(entry).length}><ActionButton tone="gray" label="Copy" focusable onClick={() => setCopying(entry)} /></Show>
          <ActionButton tone="red" icon="delete" label="Delete" focusable onClick={() => setDeleting(entry)} />
        </Row>}</For>
      </Show>
      <Checkpoints entry={checkpoints()} run={run} onClose={() => setCheckpoints(null)} />
      <Dialog open={!!copying()} title={`Copy ${copying()?.save.title ?? ""} to`} onClose={() => setCopying(null)} buttons={<ActionButton tone="gray" label="Cancel" focusable onClick={() => setCopying(null)} />}>
        <For each={copying() ? targets(copying()!) : []}>{(volume, index) => <Row icon="save" label={SaveLibrary.profileName(volume)}>
          <ActionButton tone="cyan" label="Copy here" focusable data-autofocus={index() === 0} onClick={() => { const entry = copying()!; setCopying(null); void run(() => entry.volume.saves.copyTo(entry.save.id, volume)); }} />
        </Row>}</For>
      </Dialog>
      <Dialog open={!!deleting()} title={`Delete ${deleting()?.save.title ?? ""}?`} onClose={() => setDeleting(null)} buttons={<>
        <ActionButton tone="gray" label="Cancel" focusable onClick={() => setDeleting(null)} />
        <ActionButton tone="red" label="Delete" focusable data-autofocus onClick={() => { const entry = deleting()!; setDeleting(null); void run(() => entry.volume.saves.delete(entry.save.id)); }} />
      </>}><p>The save is removed from this profile. Its checkpoints are kept.</p></Dialog>
    </Show>
  </Show>;
}
