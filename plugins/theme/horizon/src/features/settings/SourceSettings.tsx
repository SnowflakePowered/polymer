import { For, Show, createSignal } from "solid-js";
import { useLibrarySources } from "@polymer-fe/solid/settings";
import type { LibrarySource } from "@polymer-fe/frontend";
import { Button, ConfirmDialog, IconButton, ListRow, Section } from "../../ui";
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
    <Section title="Add a folder" description="Games in library folders are added automatically and kept up to date as files are added or removed. Installed PC games and installable packages are skipped.">
      <div class="horizon-source-add">
        <Button appearance="primary" pending={adding()} onClick={() => void add()}>Browse…</Button>
      </div>
    </Section>
    <Show when={migrators.length}>
      <Section title="Import from another frontend" description="Choose the folder another frontend keeps its library in. Its game folders are added, its games are imported, and favourites, ratings, categories and play history carry over.">
        <ul class="horizon-source-list">
          <For each={migrators}>{plugin => <li>
            <ListRow label={plugin.name}>
              <Button pending={migrating() === plugin.id} disabled={migrating() !== null} onClick={() => void migrate(plugin)}>Choose folder…</Button>
            </ListRow>
          </li>}</For>
        </ul>
      </Section>
    </Show>
    <Section title="Library folders">
      <Show when={list().length} fallback={<p class="hz-description">No folders have been added.</p>}>
        <ul class="horizon-source-list">
          <For each={list()}>{source => <li>
            <ListRow label={source.root} description={STATES[source.state]}>
              <Button disabled={source.state !== "watching"} onClick={() => scan(source)}>Rescan</Button>
              <IconButton icon="trash" tone="danger" label={`Remove ${source.root}`} onClick={() => setRemoving(source)} />
            </ListRow>
          </li>}</For>
        </ul>
      </Show>
    </Section>
    <ConfirmDialog open={!!removing()} title="Remove folder?" pending={pending()} confirmLabel="Remove"
      description={`Games added from ${removing()?.root ?? ""} will be removed from the library. Games you imported yourself are kept, and no files are deleted.`}
      onConfirm={() => void remove()} onClose={() => setRemoving(null)} />
  </>;
}
