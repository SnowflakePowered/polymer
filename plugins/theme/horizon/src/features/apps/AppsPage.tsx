import { createEffect, createMemo, createSignal, For, onSettled, Show } from "solid-js";
import type { AndroidApi, ApplicationInfo } from "@polymer-fe/frontend";
import { useShell } from "../../app/shell-context";
import { Button, Dialog, EmptyState, Icon, Screen, ScreenHeader, ScrollingText, Select, SettingRow, useNavigation, type Direction, type InputAction } from "../../ui";
import "./AppsPage.css";

const filters = [
  { value: "all", label: "All apps" },
  { value: "downloaded", label: "Downloaded apps" },
  { value: "system", label: "System apps" },
];
const orders = [{ value: "asc", label: "Name (A–Z)" }, { value: "desc", label: "Name (Z–A)" }];

export function AppsPage(props: { android: AndroidApi }) {
  const shell = useShell();
  const navigation = useNavigation();
  const [apps, setApps] = createSignal<readonly ApplicationInfo[]>([]);
  const [filter, setFilter] = createSignal("all");
  const [order, setOrder] = createSignal("asc");
  const [options, setOptions] = createSignal(false);
  const [focused, setFocused] = createSignal<ApplicationInfo>();
  const [error, setError] = createSignal("");
  let grid!: HTMLDivElement, sort!: HTMLButtonElement;
  let selected: ApplicationInfo | undefined;
  let launching = false;
  const visible = createMemo(() => {
    const direction = order() === "asc" ? 1 : -1;
    return apps().filter(app => filter() === "all" || app.system === (filter() === "system"))
      .sort((a, b) => direction * a.label.localeCompare(b.label));
  });
  const refresh = () => {
    try {
      setApps(props.android.applications);
      setError("");
    } catch (reason) {
      setApps([]);
      setError(String(reason));
    }
  };
  onSettled(() => {
    props.android.addEventListener("applicationschanged", refresh);
    refresh();
    return () => props.android.removeEventListener("applicationschanged", refresh);
  });
  const current = () => {
    const index = visible().findIndex(app => app.packageName === selected?.packageName &&
      app.activityName === selected.activityName && app.profileId === selected.profileId);
    return grid.querySelectorAll("button")[Math.max(0, index)] ?? sort;
  };
  createEffect(visible, () => {
    const frame = requestAnimationFrame(() => {
      if (!navigation.hasOverlay() && document.activeElement !== sort) current().focus({ preventScroll: true });
    });
    return () => cancelAnimationFrame(frame);
  });
  const focus = (app: ApplicationInfo, tile: HTMLElement) => {
    selected = app;
    setFocused(app);
    const view = grid.getBoundingClientRect(), rect = tile.getBoundingClientRect();
    const center = rect.left + rect.width / 2;
    tile.style.setProperty("--label-width", `${2 * Math.min(center - view.left, view.right - center) - 16}px`);
    const above = rect.top - view.top - parseFloat(getComputedStyle(grid).paddingTop);
    const below = rect.bottom - view.bottom + 8;
    if (above < 0 || below > 0) grid.scrollTop += above < 0 ? above : below;
  };
  const launch = async (app: ApplicationInfo) => {
    if (launching) return;
    launching = true;
    try {
      await props.android.launchIntent(app);
    } catch (reason) {
      shell.setModel(state => { state.error = `Could not open ${app.label}. ${String(reason)}`; });
    } finally {
      launching = false;
    }
  };
  const handle = (action: InputAction) => {
    if (action.type === "back") {
      shell.navigate("/home?focus=apps", true);
      return true;
    }
    if (action.type === "option" || action.type === "details" && action.origin === "keyboard") {
      setOptions(true);
      return true;
    }
    return action.type === "move" && !!action.direction && move(action.direction);
  };
  const move = (direction: Direction) => {
    if (document.activeElement === sort) {
      if (direction === "down") current().focus({ preventScroll: true });
      else navigation.bump(direction);
      return true;
    }
    const tiles = [...grid.querySelectorAll("button")];
    const index = tiles.findIndex(tile => tile === document.activeElement);
    if (index < 0) return false;
    const columns = tiles.findIndex(tile => tile.offsetTop !== tiles[0].offsetTop);
    const width = columns < 0 ? tiles.length : columns;
    let next = index + ({ left: -1, right: 1, up: -width, down: width })[direction];
    if (direction === "down" && Math.floor(index / width) < Math.floor((tiles.length - 1) / width)) next = Math.min(next, tiles.length - 1);
    if (direction === "up" && next < 0) sort.focus();
    else if (tiles[next]) { tiles[next].focus({ preventScroll: true }); navigator.vibrate?.(10); }
    else navigation.bump(direction);
    return true;
  };

  return <Screen class="horizon-apps" onAction={handle}
    hints={[{ action: "option", label: "Sort/Filter" }, { action: "back", label: "Back" }, { action: "activate", label: focused() ? "Open" : "OK" }]}>
    <ScreenHeader title="All Apps" icon={<Icon name="apps" />}>
      <button type="button" ref={sort} data-select-ring="outer" class="horizon-apps-sort" onClick={() => setOptions(true)}>
        <Show when={filter() !== "all"}><span class="horizon-apps-filter">{filters.find(item => item.value === filter())?.label} ·</span></Show>
        {orders.find(item => item.value === order())?.label}
      </button>
    </ScreenHeader>
    <div ref={grid} class="horizon-apps-grid" role="group" aria-label="Applications">
      <For each={visible()}>{app =>
        <button type="button" class="horizon-app" data-select-ring="outer" aria-label={app.label}
          onFocus={event => focus(app, event.currentTarget)} onBlur={() => setFocused(undefined)} onClick={() => void launch(app)}>
          <img src={app.icon} alt="" />
          <Show when={focused() === app}><span class="horizon-app-name"><ScrollingText active>{app.label}</ScrollingText></span></Show>
        </button>}
      </For>
      <Show when={!visible().length}>
        <EmptyState title={error() ? "Could not load apps" : filter() === "all" ? "No apps available" : "No apps match this filter"}>
          <Show when={error()}><Button onClick={refresh}>Retry</Button></Show>
        </EmptyState>
      </Show>
    </div>
    <Show when={options()}>
      <Dialog open title="Sort/Filter" onOpenChange={setOptions} returnFocus={current} actions={<Button onClick={() => setOptions(false)}>Done</Button>}>
        <SettingRow><Select label="Sort by" items={orders} value={order()} onValueChange={value => setOrder(value ?? "asc")} /></SettingRow>
        <SettingRow><Select label="Show" items={filters} value={filter()} onValueChange={value => setFilter(value ?? "all")} /></SettingRow>
      </Dialog>
    </Show>
  </Screen>;
}
