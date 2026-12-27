import { For, Show, createTrackedEffect, createEffect, createMemo, createSignal, onSettled } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { PluginPackage } from "@polymer-fe/frontend";
import { PluginIconCache } from "@polymer-fe/frontend/plugins";
import { ActionDialog, ActionRow, Button, EmptyState, ErrorState, Progress, Screen, ScreenHeader, Select, SettingRow, TextField, useNavigation } from "../../ui";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementRow } from "../storage/ManagementRow";
import { PackageDetails } from "./PackageDetails";
import { PackageReview } from "./PackageReview";
import { usePackages } from "./packages";
import "./PluginManager.css";

const pageSize = 30;
const installed = (item: PluginPackage) => !!(item.installed || item.loaded);
const resourceFilters = [
  { value: "all", label: "All resources" }, { value: "installed", label: "Installed" },
  { value: "available", label: "Available" }, { value: "updates", label: "Updates" },
];

function summary(item: PluginPackage) {
  const version = item.installed ?? item.loaded;
  const state = item.external ? [version, "Local folder"].filter(Boolean).join(" · ") : item.updateAvailable ? `${version} → ${item.latest}`
    : version ? `Installed · ${version}` : item.latest;
  const type = item.category ?? item.class;
  return [type.charAt(0).toUpperCase() + type.slice(1), state].filter(Boolean).join(" · ");
}

export function PluginManager(props: { onClose(): void }) {
  const manager = usePackages();
  const navigation = useNavigation();
  const [category, setCategory] = createSignal("installed");
  const [filter, setFilter] = createSignal("all");
  const [query, setQuery] = createSignal("");
  const [importOwner, setImportOwner] = createSignal<string>();
  const [limit, setLimit] = createSignal(pageSize);
  const [selected, setSelected] = createSignal<string>();
  let root!: HTMLDivElement;
  const plugins = createMemo(() => manager.items.filter(item => item.kind === "plugin"));
  const providers = createMemo(() => plugins().filter(item => item.hasResources));
  const provider = createMemo(() => providers().find(item => "resources:" + item.id === category()));
  const updates = createMemo(() => manager.items.filter(item => item.updateAvailable));
  const current = createMemo(() => manager.items.find(item => item.id === selected()));
  const [icons] = createResource(plugins, async rows => Object.fromEntries(await Promise.all(rows
    .filter(row => row.loaded && !row.icon)
    .map(async row => [row.id, await PluginIconCache.load(row.id)] as const))));
  const icon = (item: PluginPackage) => item.icon || icons()?.[item.owner ?? item.id];
  const categories = createMemo(() => [
    { value: "installed", label: "Installed" }, { value: "available", label: "Available" },
    { value: "updates", label: "Updates", description: updates().length ? `${updates().length} available` : undefined },
    ...providers().map(item => ({ value: "resources:" + item.id, label: item.name, description: "Resources" })),
  ]);
  const rows = createMemo(() => {
    const owner = provider()?.id;
    const pool = owner ? manager.items.filter(row => row.owner === owner) : category() === "updates" ? updates() : plugins();
    const mode = owner ? filter() : category();
    const search = query().trim().toLowerCase();
    return pool.filter(row => {
      if (mode === "installed" && !installed(row)) return false;
      if (mode === "available" && (installed(row) || !row.latest)) return false;
      if (mode === "updates" && !row.updateAvailable) return false;
      return !search || [row.name, row.id, row.category, row.class].join(" ").toLowerCase().includes(search);
    });
  });
  const panel = () => root.querySelector<HTMLElement>(".horizon-settings-panel")!;
  const focusCategory = () => root.querySelector<HTMLElement>(".hz-categories [aria-current=true]")?.focus();
  createEffect(() => [category(), filter(), query()], () => { setLimit(pageSize); });
  onSettled(() => {
    const list = panel();
    const more = () => {
      if (!selected() && limit() < rows().length && list.scrollTop + 2 * list.clientHeight >= list.scrollHeight) {
        setLimit(value => value + pageSize);
      }
    };
    list.addEventListener("scroll", more);
    return () => list.removeEventListener("scroll", more);
  });
  const changeCategory = (value: string) => {
    if (value === category()) return;
    setSelected(undefined); setQuery(""); setFilter("all"); setCategory(value);
  };
  const backToList = () => {
    const id = selected();
    setSelected(undefined);
    queueMicrotask(() => {
      const row = id && panel().querySelector<HTMLElement>(`[data-entry="${CSS.escape(id)}"]`);
      if (row) { row.focus(); row.scrollIntoView({ block: "nearest" }); }
      else focusCategory();
    });
  };
  createTrackedEffect(() => {
    if (!categories().some(item => item.value === category())) changeCategory("installed");
    if (selected() && !current()) backToList();
  });
  createEffect(selected, id => {
    if (id) queueMicrotask(() => {
      panel().scrollTop = 0;
      panel().querySelector<HTMLElement>("button")?.focus();
    });
  });
  const back = () => {
    if (selected()) backToList();
    else if (panel().contains(document.activeElement)) focusCategory();
    else props.onClose();
  };
  const refresh = () => void manager.refresh(provider()?.id);
  const leaveSearch = (event: KeyboardEvent) => {
    if (!(event.target as Element)?.matches("input:not([type=checkbox])")) return;
    const direction = event.key === "ArrowUp" ? "up" : event.key === "ArrowDown" ? "down" : undefined;
    if (direction && navigation.move(panel(), direction)) { event.preventDefault(); navigation.focusChanged(); }
  };
  return <div ref={root} class="horizon-storage-shell" onKeyDown={leaveSearch}>
    <Screen class="horizon-storage horizon-packages" hints={[{ action: "option", label: "Refresh" }, { action: "back", label: "Back" }, { action: "activate", label: "OK" }]}
      onAction={action => {
        if (action.type === "back") back();
        else if (action.type === "option" || (action.origin === "keyboard" && action.type === "details")) refresh();
        else return false;
        return true;
      }}>
      <ScreenHeader title="Manage Plugins" description={manager.notice() || undefined}>
        <Button disabled={!!manager.busy()} onClick={refresh}>{provider() ? "Refresh resources" : "Check for updates"}</Button>
      </ScreenHeader>
      <Show when={manager.busy()}>
        <div class="horizon-package-status" role="status">{manager.busy()}
          <Progress label={manager.busy()} completed={manager.progress()?.completed ?? undefined} total={manager.progress()?.total ?? undefined} />
        </div>
      </Show>
      <Show when={manager.error()}><ErrorState message={manager.error()} /></Show>
      <SettingsLayout autoFocus label="Plugin categories" value={category()} items={categories()} onValueChange={changeCategory}>
        <Show when={current()} fallback={<>
          <Show when={category() === "updates"}>
            <ActionRow disabled={!!manager.busy() || !updates().length} onClick={manager.updateAll}>Update all</ActionRow>
          </Show>
          <Show when={category() === "available"}>
            <ActionRow next disabled={!!manager.busy()} onClick={() => void manager.importFile()}>Install signed plugin…</ActionRow>
          </Show>
          <Show when={provider()}>{owner => <>
            <SettingRow><Select label="Show" value={filter()} items={resourceFilters} onValueChange={value => setFilter(value ?? "all")} /></SettingRow>
            <Show when={owner().canImport}>
              <ActionRow next disabled={!!manager.busy()} onClick={() => setImportOwner(owner().id)}>Import resource</ActionRow>
            </Show>
          </>}</Show>
          <Show when={category() !== "updates"}>
            <SettingRow><TextField label="Search" value={query()} placeholder={provider() ? "Find a resource" : "Find a plugin"} onValueChange={setQuery} /></SettingRow>
          </Show>
          <For each={rows().slice(0, limit())} fallback={<Show when={!manager.busy() && !manager.error()}>
            <EmptyState title={query() ? "No matches" : category() === "updates" ? "No updates listed" : "No items listed"}
              description={query() ? "Try a different search." : "Refresh the catalog to check for new releases."} />
          </Show>}>{item =>
            <ManagementRow id={item.id} title={item.name} description={summary(item)} icon={icon(item)} fallback={item.kind === "resource" ? "storage" : "settings"} onOpen={() => setSelected(item.id)}>
              <Show when={item.updateAvailable}><small class="horizon-package-update">{item.newPermissions.length ? "Review permissions" : "Update available"}</small></Show>
            </ManagementRow>}
          </For>
          <Show when={limit() < rows().length}>
            <ActionRow onClick={() => setLimit(value => value + pageSize)}>Show more</ActionRow>
          </Show>
        </>}>{item =>
          <PackageDetails item={item()} icon={icon(item())} manager={manager} back={backToList} resources={() => {
            changeCategory("resources:" + item().id);
            queueMicrotask(focusCategory);
          }} />}
        </Show>
      </SettingsLayout>
      <Show when={importOwner()} keyed>{owner =>
        <ActionDialog open title="Import resource" onClose={() => setImportOwner(undefined)} actions={[
          { label: "Import from ZIP…", run: () => void manager.importFile(owner) },
          { label: "Import from folder…", run: () => void manager.importFile(owner, true) },
        ]} />}
      </Show>
      <Show when={!manager.busy() && manager.review()}>{review => <PackageReview review={review()} close={() => manager.setReview(undefined)} />}</Show>
    </Screen>
  </div>;
}
