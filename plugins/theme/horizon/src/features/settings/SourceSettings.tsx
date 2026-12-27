import { For, Show, createSignal } from "solid-js";
import { useLibrarySources } from "@polymer-fe/solid/settings";
import type { LibrarySource } from "@polymer-fe/frontend";
import { ActionDialog, ActionRow, ConfirmDialog, Section } from "../../ui";
import { useShell } from "../../app/shell-context";
import "./SourceSettings.css";

const STATES: Record<LibrarySource["state"], string> = {
  watching: "Watching for changes",
  scanning: "Scanning…",
  offline: "Not reachable. Its games stay in the library until it returns.",
  idle: "Waiting",
};

export function SourceSettings() {
  const shell = useShell();
  const fail = (error: unknown) => shell.setModel("error", error instanceof Error ? error.message : String(error));
  const { list, migrators, migrating, migrate, add: browse, remove: drop, scan } = useLibrarySources(fail);
  const [adding, setAdding] = createSignal(false);
  const [removing, setRemoving] = createSignal<LibrarySource | null>(null);
  const [selected, setSelected] = createSignal<LibrarySource | null>(null);
  const [pending, setPending] = createSignal(false);
  const add = async () => {
    setAdding(true);
    await browse();
    setAdding(false);
  };
  const remove = async () => {
    const source = removing();
    if (!source) return;
    setPending(true);
    if (await drop(source)) setRemoving(null);
    setPending(false);
  };

  return <>
    <ActionRow next pending={adding()} onClick={() => void add()}>Add folder</ActionRow>
    <Show when={migrators.length}>
      <Section title="Import from another frontend">
        <ul class="horizon-source-list">
          <For each={migrators}>{plugin => <li>
            <ActionRow next pending={migrating() === plugin.id} disabled={migrating() !== null} onClick={() => void migrate(plugin)}>{plugin.name}</ActionRow>
          </li>}</For>
        </ul>
      </Section>
    </Show>
    <Section title="Library folders">
      <Show when={list().length} fallback={<p class="hz-description">No folders have been added.</p>}>
        <ul class="horizon-source-list">
          <For each={list()}>{source => <li>
            <ActionRow next description={STATES[source.state]} onClick={() => setSelected(source)}>{source.root}</ActionRow>
          </li>}</For>
        </ul>
      </Show>
    </Section>
    <ActionDialog open={!!selected()} title={selected()?.root ?? ""} onClose={() => setSelected(null)} actions={[
      { label: "Rescan", disabled: selected()?.state !== "watching", run: () => { const source = selected(); if (source) void scan(source); } },
      { label: "Remove", danger: true, run: () => setRemoving(selected()) },
    ]} />
    <ConfirmDialog open={!!removing()} title="Remove folder?" pending={pending()} confirmLabel="Remove"
      description={`Games added from ${removing()?.root ?? ""} will be removed from the library. Games you imported yourself are kept, and no files are deleted.`}
      onConfirm={() => void remove()} onClose={() => setRemoving(null)} />
  </>;
}
