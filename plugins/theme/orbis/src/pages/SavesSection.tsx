import { For, Show, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { SaveLibrary, SAVE_OPERATIONS, type SaveEntry as Entry } from "@polymer-fe/frontend/saves";
import { useShell } from "../app/shell";
import { ActionButton, Dialog, Row } from "../ui/controls";
import { ContentEntry } from "./ContentEntry";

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

export function SavesSection(props: {
  entries: Entry[];
  profiles: ConsoleStorageVolume[];
  refresh(): Promise<void>;
}) {
  const shell = useShell();
  const [selected, setSelected] = createSignal<Entry | null>(null);
  const [checkpoints, setCheckpoints] = createSignal<Entry | null>(null);
  const [copying, setCopying] = createSignal<Entry | null>(null);
  const [deleting, setDeleting] = createSignal<Entry | null>(null);
  const [busy, setBusy] = createSignal(false);
  const run = async (action: () => Promise<unknown>) => {
    if (busy()) return;
    setBusy(true);
    try { await action(); await props.refresh(); } catch (error) { shell.fail(error); } finally { setBusy(false); }
  };
  const targets = (entry: Entry) => props.profiles.filter(volume =>
    volume.kind !== "battery" && volume.kind === entry.volume.kind && volume.id !== entry.volume.id);
  return <>
    <For each={props.entries} fallback={<Row icon="save" label="No saves yet." />}>{entry =>
      <ContentEntry title={entry.save.title} caption={when(entry.save.modified)} bytes={entry.save.byteLength}
        icon="save" image={entry.save.icon} open={() => setSelected(entry)} />
    }</For>
    <Show when={selected()} keyed>{entry =>
      <Dialog open title={entry.save.title} onClose={() => setSelected(null)} buttons={<ActionButton action="back" tone="gray" label="Close" focusable onClick={() => setSelected(null)} />}>
        <p>{SaveLibrary.profileName(entry.volume)} · {formatBytes(entry.save.byteLength)} · {entry.save.versions} checkpoint{entry.save.versions === 1 ? "" : "s"}</p>
        <p>{when(entry.save.modified)}</p>
        <ActionButton tone="cyan" label="Checkpoints" focusable data-autofocus onClick={() => { setSelected(null); setCheckpoints(entry); }} />
        <Show when={targets(entry).length}><ActionButton tone="gray" label="Copy" focusable onClick={() => { setSelected(null); setCopying(entry); }} /></Show>
        <ActionButton tone="red" label="Delete" focusable onClick={() => { setSelected(null); setDeleting(entry); }} />
      </Dialog>
    }</Show>
    <Checkpoints entry={checkpoints()} run={run} onClose={() => setCheckpoints(null)} />
    <Dialog open={!!copying()} title={`Copy ${copying()?.save.title ?? ""} to`} onClose={() => setCopying(null)} buttons={<ActionButton tone="gray" label="Cancel" focusable onClick={() => setCopying(null)} />}>
      <For each={copying() ? targets(copying()!) : []}>{(volume, index) => <Row icon="save" label={SaveLibrary.profileName(volume)}>
        <ActionButton tone="cyan" label="Copy here" focusable data-autofocus={index() === 0} onClick={() => { const entry = copying()!; setCopying(null); void run(() => entry.volume.saves.copyTo(entry.save.id, volume)); }} />
      </Row>}</For>
    </Dialog>
    <Dialog open={!!deleting()} title={`Delete ${deleting()?.save.title ?? ""}?`} onClose={() => setDeleting(null)} buttons={<>
      <ActionButton tone="gray" label="Cancel" focusable data-autofocus onClick={() => setDeleting(null)} />
      <ActionButton tone="red" label="Delete" focusable onClick={() => { const entry = deleting()!; setDeleting(null); void run(() => entry.volume.saves.delete(entry.save.id)); }} />
    </>}><p>The save is removed from this profile. Its checkpoints are kept.</p></Dialog>
  </>;
}
