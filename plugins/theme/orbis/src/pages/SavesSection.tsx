import { For, Show, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { StorageSave } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { BatteryProfile, SaveLibrary, SAVE_OPERATIONS, type SaveEntry as Entry } from "@polymer-fe/frontend/saves";
import { KeyboardPrompt } from "./game/Keyboard";
import { platformName, useShell } from "../app/shell";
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
  const [adding, setAdding] = createSignal(false);
  const [volumes, { refetch: reload }] = createResource(() => SaveLibrary.volumes());
  const platforms = createMemo(() => [...new Set((volumes() ?? []).map(volume => volume.platform))]);
  const [chosenPlatform, setPlatform] = createSignal("");
  const platform = () => platforms().includes(chosenPlatform()) ? chosenPlatform() : platforms()[0] ?? "";
  const profiles = () => (volumes() ?? []).filter(volume => volume.platform === platform());
  const [chosenProfile, setProfile] = createSignal("");
  const profile = createMemo(() => profiles().find(volume => volume.id === chosenProfile()) ?? profiles().find(v => v.kind === "battery" && v.active) ?? profiles()[0]);
  const [saves, { refetch }] = createResource(profile, volume => SaveLibrary.entries([volume]));
  const select = (id: string) => {
    const volume = profiles().find(item => item.id === id);
    if (volume?.kind === "battery") void BatteryProfile.select(volume).then(() => setProfile(id), shell.fail);
    else setProfile(id);
  };
  const [checkpoints, setCheckpoints] = createSignal<Entry | null>(null);
  const [copying, setCopying] = createSignal<Entry | null>(null);
  const [deleting, setDeleting] = createSignal<Entry | null>(null);
  const [busy, setBusy] = createSignal(false);
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    setBusy(true);
    try { await action(); await refetch(); } catch (error) { shell.fail(error); } finally { setBusy(false); }
  };
  const targets = (entry: Entry) => profiles().filter(volume => volume.kind !== "battery").filter(volume => volume.id !== entry.volume.id && volume.kind === entry.volume.kind);
  const describe = (save: StorageSave) => [formatBytes(save.byteLength), when(save.modified), `${save.versions} checkpoint${save.versions === 1 ? "" : "s"}`].join(" · ");
  return <Show when={volumes()} fallback={<Row icon="save" busy label="Loading saves…" />}>
    <Show when={platforms().length} fallback={<Row icon="save" label="Saves appear here after you play a game." />}>
      <OptionStrip label="System" value={platform()} options={platforms().map(value => ({ value, label: platformName(value) }))} onChange={setPlatform} />
      <Show when={profiles().length > 1}><OptionStrip label="Profile" value={profile()!.id} options={profiles().map(volume => ({ value: volume.id, label: SaveLibrary.profileName(volume) }))} onChange={select} /></Show>
      <Show when={profile()?.kind === "battery"}>
        <Row icon="save" label={`Playing as ${profile()!.label}`}><ActionButton label="Add profile" focusable onClick={() => setAdding(true)} /></Row>
        <Show when={adding()}><KeyboardPrompt request={{ id: 0, kind: "keyboard", title: "New profile", text: "Profile name", initialText: "", maxLength: 32, error: null, buttons: [] }}
          onFinish={(result, name) => {
            setAdding(false);
            if (result === "submit") void run(async () => {
              const created = await BatteryProfile.create(platform(), name);
              await reload();
              setProfile(created.id);
            });
          }} /></Show>
      </Show>
      <Show when={!saves.loading && saves()?.length} fallback={<Row icon="save" busy={!saves()} label={saves() ? "No saves yet." : "Loading saves…"} />}>
        <For each={saves()}>{entry => <Row icon="save" image={entry.save.icon} caption={describe(entry.save)} label={entry.save.title}>
          <ActionButton tone="cyan" label="Checkpoints" focusable onClick={() => setCheckpoints(entry)} />
          <Show when={entry.volume.kind !== "battery" && targets(entry).length}><ActionButton tone="gray" label="Copy" focusable onClick={() => setCopying(entry)} /></Show>
          <ActionButton tone="red" label="Delete" focusable onClick={() => setDeleting(entry)} />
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
