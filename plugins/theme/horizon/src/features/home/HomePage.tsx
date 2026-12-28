import { For, Show, createEffect, createMemo, createSignal } from "solid-js";
import { Motion } from "solid-motion";
import { useSearchParams } from "@solidjs/router";
import { useShell } from "../../app/shell-context";
import { AvatarButton } from "../../components/AvatarButton";
import { ActionHints, Icon, ScrollingText, useInputScope, useNavigation, type Direction, type IconName, type Tone } from "../../ui";
import { useSaveProfiles } from "../saves/SaveProfiles";
import { StatusBar } from "./StatusBar";
import { platformArt } from "./platform-art";
import "./HomePage.css";

const DOCK: readonly { path: string; icon: IconName; label: string; tone: Tone }[] = [
  { path: "/saves", icon: "saves", label: "Saves", tone: "action" },
  { path: "/storage", icon: "storage", label: "System Storage", tone: "focus" },
  { path: "/controllers", icon: "gamepad", label: "Controllers", tone: "muted" },
  { path: "/accounts", icon: "user", label: "Accounts", tone: "muted" },
  { path: "/settings", icon: "settings", label: "Settings", tone: "muted" },
];

export function HomePage() {
  const shell = useShell();
  const [query] = useSearchParams();
  const profiles = useSaveProfiles();
  const navigation = useNavigation();
  let root!: HTMLElement, track!: HTMLDivElement;
  let previousTile: Element | null = null;
  const platforms = createMemo(() => window.Polymer.library.games.platforms().catch(() => []), { loadingValue: undefined });
  const current = () => shell.model.libraryQuery.platforms[0] ?? null;
  const [focused, setFocused] = createSignal<string>();
  const [closing, setClosing] = createSignal<"select" | "back">();
  const reducedMotion = () => window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  const openLibrary = (platform?: string | null) => {
    if (closing()) return;
    setClosing(platform === undefined ? "back" : "select");
    if (platform !== undefined) shell.queryLibrary({ platforms: platform ? [platform] : [] });
    if (reducedMotion()) shell.navigate("/");
  };
  const reveal = (tile: HTMLElement) => requestAnimationFrame(() => {
    const view = track.getBoundingClientRect(), rect = tile.getBoundingClientRect();
    const margin = track.firstElementChild!.getBoundingClientRect().left - view.left + track.scrollLeft;
    const before = rect.left - view.left - margin, after = rect.right - view.right + margin;
    const offset = before < 0 ? before : after > 0 ? after : 0;
    if (offset) track.scrollTo({ left: track.scrollLeft + offset, behavior: reducedMotion() ? "auto" : "smooth" });
  });
  const center = (element: Element) => { const rect = element.getBoundingClientRect(); return rect.left + rect.width / 2; };
  const move = (active: Element, row: Element, direction: Direction) => {
    const step = direction === "left" || direction === "up" ? -1 : 1;
    let next: HTMLElement | undefined;
    if (direction === "left" || direction === "right") {
      const items = [...row.querySelectorAll<HTMLElement>("button")];
      next = items[items.indexOf(active as HTMLElement) + step];
    } else {
      const rows = [...root.querySelectorAll("[data-home-row]")], x = center(active);
      next = [...rows[rows.indexOf(row) + step]?.querySelectorAll<HTMLElement>("button") ?? []]
        .sort((a, b) => Math.abs(center(a) - x) - Math.abs(center(b) - x))[0];
    }
    if (next) next.focus();
    else navigation.bump(direction);
  };
  useInputScope(() => ({ root, navigation: true,
    hints: () => [{ action: "back", label: "Library" }, { action: "activate", label: "OK" }],
    handle: action => {
      if (closing()) return true;
      if (action.type === "back") { openLibrary(); return true; }
      const active = document.activeElement, row = active?.closest("[data-home-row]");
      if (action.type !== "move" || !active || !row) return false;
      if (action.direction) move(active, row, action.direction);
      return true;
    },
  }));
  createEffect(platforms, items => {
    if (!items) return;
    const target = query.focus === "apps" ? "[data-apps]" : "[aria-pressed='true']";
    const frame = requestAnimationFrame(() => (track.querySelector<HTMLElement>(target) ?? track.querySelector<HTMLElement>("button"))?.focus());
    return () => cancelAnimationFrame(frame);
  });
  return <main ref={root} class="horizon-home" data-closing={closing()}
    onFocusIn={event => {
      const tile = track.contains(event.target) ? event.target : null;
      if (tile && previousTile && tile !== previousTile) navigator.vibrate?.(10);
      previousTile = tile;
    }}
    onFocusOut={event => event.target.removeAttribute("data-bump")}>
    <header class="horizon-home-header" data-home-row><AvatarButton /><StatusBar /></header>
    <Motion.div ref={track} class="horizon-home-track" data-home-row role="group" aria-label="Systems"
      initial={reducedMotion() ? false : { opacity: 0, transform: "translateY(1.25rem)" }}
      animate={closing()
        ? { opacity: 0, transform: [null, "translateY(1rem)", "translateY(1.1875rem)", "translateY(1.25rem)"] }
        : { opacity: 1, transform: [null, "translateY(.3125rem)", "translateY(0rem)", "translateY(0rem)"] }}
      transition={{ duration: .2, ease: closing() ? "easeIn" : [.25, .1, .25, 1], transform: { times: [0, closing() ? .33 : .25, .58, 1] } }}
      onMotionComplete={event => { if (closing() && event.detail.target.opacity === 0) shell.navigate("/"); }}
      onWheel={event => { track.scrollLeft += event.deltaY || event.deltaX; }}>
      <button type="button" class="horizon-home-tile" aria-pressed={current() === null ? "true" : "false"} onFocus={event => reveal(event.currentTarget)} onClick={() => openLibrary(null)}>
        <span class="horizon-home-name">All systems</span>
        <span class="horizon-home-square" data-all data-select-ring="outer" aria-hidden="true">
          <Icon name="library" tone="onBrand" />
        </span>
      </button>
      <For each={platforms()}>{platform => {
        const name = window.Polymer.machine(platform)?.name ?? platform, art = platformArt(platform);
        return <button type="button" class="horizon-home-tile" aria-label={name} aria-pressed={current() === platform ? "true" : "false"} onFocus={event => { setFocused(platform); reveal(event.currentTarget); }} onBlur={() => setFocused(undefined)} onClick={() => openLibrary(platform)}>
          <span class="horizon-home-name"><ScrollingText active={focused() === platform}>{name}</ScrollingText></span>
          <span class="horizon-home-square" style={{ "background-color": art.color }} data-select-ring="outer" aria-hidden="true">
            <span class="horizon-home-photo"><Show when={art.photo} fallback={<Icon name="gamepad" tone="onBrand" strokeWidth={1.2} />}>{src => <img src={src()} alt="" />}</Show></span>
            <span class="horizon-home-logo"><Show when={art.logo} fallback={name}>{src => <img src={src()} alt="" />}</Show></span>
          </span>
        </button>;
      }}</For>
      <Show when={window.Polymer.android}>
        <button type="button" class="horizon-home-tile" data-apps onFocus={event => reveal(event.currentTarget)} onClick={() => shell.navigate("/apps")}>
          <span class="horizon-home-name">All Apps</span>
          <span class="horizon-home-square" data-all data-select-ring="outer"><Icon name="apps" tone="onBrand" /></span>
        </button>
      </Show>
      <span class="horizon-home-end" aria-hidden="true" />
    </Motion.div>
    <nav class="horizon-home-dock" data-home-row aria-label="Library sections">
      <For each={DOCK}>{item =>
        <button type="button" class="horizon-home-dock-button" data-brand={item.tone === "onBrand" || undefined} data-select-ring="outer" aria-label={item.label} onClick={() => item.path === "/saves" ? profiles.pick() : shell.navigate(item.path)}>
          <Icon name={item.icon} tone={item.tone} strokeWidth={1.6} />
          <span class="horizon-home-name">{item.label}</span>
        </button>
      }</For>
    </nav>
    <ActionHints />
  </main>;
}
