import { For, Show, createMemo, createResource, createSignal } from "solid-js";
import type { ConsoleStorageVolume, SaveCommitOperation, StorageSave } from "@polymer-fe/frontend";
import { platformName, useShell } from "../app/shell";
import { ActionButton, Dialog, OptionStrip, Row } from "../ui/controls";

type Entry = { volume: ConsoleStorageVolume; save: StorageSave };

const OPERATIONS: Record<SaveCommitOperation, string> = { initialImport: "Imported", autosave: "Autosave", manual: "Manual", restore: "Restored" };
const when = (timestamp: string) => new Date(timestamp).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
const profileName = (volume: ConsoleStorageVolume) => volume.label || "Default";

function Checkpoints(props: { entry: Entry | null; run(action: () => Promise<unknown>): Promise<void>; onClose(): void }) {
  const [history, { refetch }] = createResource(() => props.entry ?? false, async entry => (await entry.volume.saves.history(entry.save.id)).sort((a, b) => Date.parse(b.timestamp) - Date.parse(a.timestamp)));
  return <Dialog open={!!props.entry} title={`Checkpoints · ${props.entry?.save.title ?? ""}`} onClose={props.onClose} buttons={<ActionButton tone="gray" label="Close" data-autofocus focusable onClick={props.onClose} />}>
    <p>Restoring keeps the current save as a checkpoint.</p>
    <For each={history()}>{(commit, index) => <Row icon="save" caption={index() === 0 ? "Current" : OPERATIONS[commit.operation]} label={when(commit.timestamp)}>
      <Show when={index() > 0}><ActionButton tone="cyan" label="Restore" focusable onClick={() => void props.run(async () => { await props.entry!.volume.saves.restore(props.entry!.save.id, commit.id); await refetch(); })} /></Show>
    </Row>}</For>
  </Dialog>;
}

export function SavesSection() {
  const shell = useShell();
  const [volumes] = createResource(async () => (await window.Polymer.consolestorage.Storage.list()).filter(volume => volume.kind !== "nand"));
  const platforms = createMemo(() => [...new Set((volumes() ?? []).map(volume => volume.platform))]);
  const [chosenPlatform, setPlatform] = createSignal("");
  const platform = () => platforms().includes(chosenPlatform()) ? chosenPlatform() : platforms()[0] ?? "";
  const profiles = () => (volumes() ?? []).filter(volume => volume.platform === platform() && volume.kind !== "battery");
  const [chosenProfile, setProfile] = createSignal("");
  const profile = () => profiles().find(volume => volume.id === chosenProfile()) ?? profiles()[0];
  const sources = () => profile() ? [profile()!] : (volumes() ?? []).filter(volume => volume.platform === platform() && volume.kind === "battery");
  const [saves, { refetch }] = createResource(sources, async list => (await Promise.all(list.map(async volume => (await volume.saves.list()).map(save => ({ volume, save: { ...save, title: save.title.normalize("NFKC").trim() } }))))).flat());
  const [checkpoints, setCheckpoints] = createSignal<Entry | null>(null);
  const [copying, setCopying] = createSignal<Entry | null>(null);
  const [deleting, setDeleting] = createSignal<Entry | null>(null);
  const [busy, setBusy] = createSignal(false);
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    setBusy(true);
    try { await action(); await refetch(); } catch (error) { shell.fail(error); } finally { setBusy(false); }
  };
  const targets = (entry: Entry) => profiles().filter(volume => volume.id !== entry.volume.id);
  const describe = (save: StorageSave) => [`${Math.max(1, Math.ceil(save.byteLength / 1024)).toLocaleString()} KB`, when(save.modified), `${save.versions} checkpoint${save.versions === 1 ? "" : "s"}`].join(" · ");
  return <Show when={volumes()} fallback={<Row icon="save" label="Loading saves…" />}>
    <Show when={platforms().length} fallback={<Row icon="save" label="Saves appear here after you play a game." />}>
      <OptionStrip label="System" value={platform()} options={platforms().map(value => ({ value, label: platformName(value) }))} onChange={setPlatform} />
      <Show when={profiles().length > 1}><OptionStrip label="Profile" value={profile()!.id} options={profiles().map(volume => ({ value: volume.id, label: profileName(volume) }))} onChange={setProfile} /></Show>
      <Show when={saves()?.length} fallback={<Row icon="save" label={saves() ? "No saves yet." : "Loading saves…"} />}>
        <For each={saves()}>{entry => <Row icon="save" caption={describe(entry.save)} label={entry.save.title}>
          <ActionButton tone="cyan" label="Checkpoints" focusable onClick={() => setCheckpoints(entry)} />
          <Show when={entry.volume.kind !== "battery" && targets(entry).length}><ActionButton tone="gray" label="Copy" focusable onClick={() => setCopying(entry)} /></Show>
          <ActionButton tone="red" icon="delete" label="Delete" focusable onClick={() => setDeleting(entry)} />
        </Row>}</For>
      </Show>
      <Checkpoints entry={checkpoints()} run={run} onClose={() => setCheckpoints(null)} />
      <Dialog open={!!copying()} title={`Copy ${copying()?.save.title ?? ""} to`} onClose={() => setCopying(null)} buttons={<ActionButton tone="gray" label="Cancel" focusable onClick={() => setCopying(null)} />}>
        <For each={copying() ? targets(copying()!) : []}>{(volume, index) => <Row icon="save" label={profileName(volume)}>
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
