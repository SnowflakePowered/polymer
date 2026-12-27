import { For, Show, createTrackedEffect, createMemo, createSignal, onCleanup } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { formatBytes } from "@polymer-fe/frontend/format";
import { ActionRow, Button, SettingRow, Section, DetailList, ListRow, Select, TextField, ConfirmDialog } from "../../ui";
import { importSystemFiles } from "@polymer-fe/solid/settings";
import type { ImportedKey, Job } from "@polymer-fe/frontend";
import { useShell } from "../../app/shell-context";

const VISIBLE_KEYS = 100;

export function KeySettings(props: { kind: "firmware" | "keys" }) {
  const shell = useShell();
  const [visible, setVisible] = createSignal(VISIBLE_KEYS);
  const [platform, setPlatform] = createSignal<string | null>(null);
  const [filter, setFilter] = createSignal("");
  const [removing, setRemoving] = createSignal<ImportedKey | null>(null);
  const [pending, setPending] = createSignal(false);
  const [stored, { refetch: refetchPlatforms }] = createResource(() => window.Polymer.library[props.kind].platforms());
  const platforms = createMemo(() => [...new Set([
    ...(stored() ?? []),
    ...props.kind === "keys" ? shell.model.libraryGames.filter(game => game.missingKey).map(game => game.platform) : [],
  ])].sort().map(value => ({ value, label: window.Polymer.machine(value)?.name ?? value })));
  createTrackedEffect(() => {
    const items = platforms();
    if (!items.some(item => item.value === platform())) setPlatform(items[0]?.value ?? null);
  });
  const [keys, { refetch: refetchKeys }] = createResource(() => props.kind === "keys" ? platform() : null, selected => window.Polymer.library.keys.list(selected));
  const [firmware, { refetch: refetchFirmware }] = createResource(() => props.kind === "firmware" ? platform() : null, selected => window.Polymer.library.firmware.list(selected));
  const matching = createMemo(() => {
    const query = filter().trim().toLowerCase();
    return (keys() ?? []).filter(key => !query || key.id.toLowerCase().includes(query) || key.titleId?.toLowerCase().includes(query));
  });
  createTrackedEffect(() => { platform(); filter(); setVisible(VISIBLE_KEYS); });
  const missing = () => shell.model.libraryGames.flatMap(game => game.platform === platform() && game.missingKey
    ? [{ label: game.name, value: game.missingKey.id }] : []);

  const contentChanged = () => { void refetchPlatforms(); void refetchKeys(); void refetchFirmware(); };
  const jobChanged = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    if (job.kind === "import" && job.state === "completed") contentChanged();
  };
  window.Polymer.library.addEventListener("contentchange", contentChanged);
  window.Polymer.jobs.addEventListener("jobchange", jobChanged);
  onCleanup(() => {
    window.Polymer.library.removeEventListener("contentchange", contentChanged);
    window.Polymer.jobs.removeEventListener("jobchange", jobChanged);
  });

  const remove = async () => {
    const key = removing(), selected = platform();
    if (!key || !selected) return;
    setPending(true);
    try {
      await window.Polymer.library.keys.remove(selected, key.namespace, key.id);
      setRemoving(null);
    } catch (error) {
      shell.setModel(state => { state.error = error instanceof Error ? error.message : String(error); });
    } finally {
      setPending(false);
    }
  };

  return <>
    <ActionRow next onClick={() => void importSystemFiles({ import: shell.importFile }, error => shell.setModel(state => { state.error = error instanceof Error ? error.message : String(error); }))}>Import {props.kind}</ActionRow>
    <Show when={platforms().length} fallback={<p class="hz-description">Nothing has been imported.</p>}>
      <SettingRow>
        <Select label="Platform" items={platforms()} value={platform()} onValueChange={setPlatform} />
      </SettingRow>
      <Show when={props.kind === "keys" && missing().length}>
        <Section title="Missing keys">
          <DetailList items={missing()} />
        </Section>
      </Show>
      <Show when={props.kind === "firmware"}><Section title="Firmware">
        <Show when={firmware()?.length} fallback={<p class="hz-description">No firmware has been installed for this platform.</p>}>
          <ul class="horizon-settings-list">
            <For each={firmware()}>{file => <li><ListRow label={file.names[0] ?? file.label} description={formatBytes(file.byteLength)} focusable /></li>}</For>
          </ul>
        </Show>
      </Section></Show>
      <Show when={props.kind === "keys"}><Section title="Keys">
        <Show when={(keys()?.length ?? 0) > VISIBLE_KEYS}>
          <SettingRow><TextField label="Filter" placeholder="Key or title ID" value={filter()} onValueChange={setFilter} /></SettingRow>
        </Show>
        <Show when={matching().length} fallback={<p class="hz-description">{keys()?.length ? "No keys match the filter." : "No keys have been imported for this platform."}</p>}>
          <ul class="horizon-settings-list">
            <For each={matching().slice(0, visible())}>{key => <li data-nav-group>
              <ListRow label={key.id} description={[key.namespace === "content" ? "Content key" : "System key", key.titleId, formatBytes(key.byteLength)].filter(Boolean).join(" · ")}><Button appearance="danger" onClick={() => setRemoving(key)}>Delete</Button></ListRow>
            </li>}</For>
          </ul>
          <Show when={matching().length > visible()}>
            <ActionRow next onClick={() => setVisible(count => count + VISIBLE_KEYS)}>Show more keys</ActionRow>
          </Show>
        </Show>
      </Section></Show>
    </Show>
    <ConfirmDialog open={!!removing()} title="Delete key?" pending={pending()} confirmLabel="Delete"
      description={`${removing()?.id ?? ""} will be removed. Games that need it will not start until it is imported again.`}
      onConfirm={() => void remove()} onClose={() => setRemoving(null)} />
  </>;
}
