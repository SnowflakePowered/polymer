import { For, Show, createEffect, createResource } from "solid-js";
import { useShell } from "../../app/shell-context";
import { AvatarButton } from "../../components/AvatarButton";
import { ActionHints, Icon, useInputScope, useNavigation, type IconName, type Tone } from "../../ui";
import { StatusBar } from "./StatusBar";
import { platformArt } from "./platform-art";
import "./HomePage.css";

const DOCK: readonly { path: string; icon: IconName; label: string; tone: Tone }[] = [
  { path: "/", icon: "library", label: "Library", tone: "onBrand" },
  { path: "/saves", icon: "saves", label: "Saves", tone: "action" },
  { path: "/storage", icon: "storage", label: "System Storage", tone: "focus" },
  { path: "/controllers", icon: "gamepad", label: "Controllers", tone: "muted" },
  { path: "/accounts", icon: "user", label: "Accounts", tone: "muted" },
  { path: "/settings", icon: "settings", label: "Settings", tone: "muted" },
];

export function HomePage() {
  const shell = useShell();
  const navigation = useNavigation();
  let root!: HTMLElement, track!: HTMLDivElement;
  const [platforms] = createResource(() => window.Polymer.library.games.platforms(), { initialValue: [] });
  const current = () => shell.model.libraryQuery.platforms[0] ?? null;
  const choose = (platform: string | null) => {
    shell.queryLibrary({ platforms: platform ? [platform] : [] });
    shell.navigate("/");
  };
  const reveal = (tile: HTMLElement) => requestAnimationFrame(() => {
    const view = track.getBoundingClientRect(), rect = tile.getBoundingClientRect();
    const margin = track.firstElementChild!.getBoundingClientRect().left - view.left + track.scrollLeft;
    const before = rect.left - view.left - margin, after = rect.right - view.right + margin;
    const offset = before < 0 ? before : after > 0 ? after : 0;
    if (offset) track.scrollTo({ left: track.scrollLeft + offset, behavior: "smooth" });
  });
  const center = (element: Element) => { const rect = element.getBoundingClientRect(); return rect.left + rect.width / 2; };
  useInputScope(() => ({ root, navigation: true,
    hints: () => [{ action: "back", label: "Library" }, { action: "activate", label: "OK" }],
    handle: action => {
      if (action.type === "back") { shell.navigate("/"); return true; }
      const active = document.activeElement, row = active?.closest("[data-home-row]");
      if (action.type !== "move" || !active || !row) return false;
      const step = action.direction === "left" || action.direction === "up" ? -1 : 1;
      let next: HTMLElement | undefined;
      if (action.direction === "left" || action.direction === "right") {
        const items = [...row.querySelectorAll<HTMLElement>("button")];
        next = items[items.indexOf(active as HTMLElement) + step];
      } else {
        const rows = [...root.querySelectorAll("[data-home-row]")], x = center(active);
        next = [...rows[rows.indexOf(row) + step]?.querySelectorAll<HTMLElement>("button") ?? []]
          .sort((a, b) => Math.abs(center(a) - x) - Math.abs(center(b) - x))[0];
      }
      if (next) next.focus(); else navigation.sounds.play("blocked");
      return true;
    },
  }));
  createEffect(() => {
    if (platforms.loading) return;
    requestAnimationFrame(() => (track.querySelector<HTMLElement>("[aria-pressed='true']") ?? track.querySelector<HTMLElement>("button"))?.focus());
  });
  return <main ref={root} class="horizon-home">
    <header class="horizon-home-header" data-home-row><AvatarButton /><StatusBar /></header>
    <div ref={track} class="horizon-home-track" data-home-row role="group" aria-label="Systems" onWheel={event => { track.scrollLeft += event.deltaY || event.deltaX; }}>
      <button type="button" class="horizon-home-tile" aria-pressed={current() === null} onFocus={event => reveal(event.currentTarget)} onClick={() => choose(null)}>
        <span class="horizon-home-name">All systems</span>
        <span class="horizon-home-square" data-all data-select-ring="outer" aria-hidden="true">
          <span class="horizon-home-photo"><For each={platforms().map(platform => platformArt(platform).photo).filter(Boolean).slice(0, 4)} fallback={<Icon name="library" tone="onBrand" strokeWidth={1.2} />}>{src => <img src={src} alt="" />}</For></span>
          <span class="horizon-home-logo">All systems</span>
        </span>
      </button>
      <For each={platforms()}>{platform => {
        const name = window.Polymer.machine(platform)?.name ?? platform, art = platformArt(platform);
        return <button type="button" class="horizon-home-tile" aria-label={name} aria-pressed={current() === platform} onFocus={event => reveal(event.currentTarget)} onClick={() => choose(platform)}>
          <span class="horizon-home-name">{name}</span>
          <span class="horizon-home-square" style={{ "background-color": art.color }} data-select-ring="outer" aria-hidden="true">
            <span class="horizon-home-photo"><Show when={art.photo} fallback={<Icon name="gamepad" tone="onBrand" strokeWidth={1.2} />}>{src => <img src={src()} alt="" />}</Show></span>
            <span class="horizon-home-logo"><Show when={art.logo} fallback={name}>{src => <img src={src()} alt="" />}</Show></span>
          </span>
        </button>;
      }}</For>
      <span class="horizon-home-end" aria-hidden="true" />
    </div>
    <nav class="horizon-home-dock" data-home-row aria-label="Library sections">
      <For each={DOCK}>{item =>
        <button type="button" class="horizon-home-dock-button" data-brand={item.tone === "onBrand" || undefined} data-select-ring="outer" aria-label={item.label} onClick={() => shell.navigate(item.path)}>
          <Icon name={item.icon} tone={item.tone} strokeWidth={1.6} />
          <span class="horizon-home-name">{item.label}</span>
        </button>
      }</For>
    </nav>
    <ActionHints />
  </main>;
}
