import { For, Show, createMemo, createResource, type JSX } from "solid-js";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import { platformName, useShell, type Section } from "../app/shell";
import { ACCENT, Button, Glass, Icon, Page, Picker, Row, Sheet } from "../ui/controls";
import { Systems } from "../ui/systems";
import { SettingsSheet } from "./SettingsSheet";

const CELL = 150;

function sectionTitle(section: Section) {
  if (section === "all") return "All Games";
  if (section === "favorites") return "Favorites";
  if (section === "recent") return "Recently Played";
  return platformName(section.slice(9));
}

function SystemIcon(props: { platform: string; class?: string }) {
  return <Show when={Systems.icon(props.platform)} fallback={<Icon name="gamepad" class={props.class} />}>{src => <img class={props.class} src={src()} alt="" />}</Show>;
}

function Source(props: { section: Section; label: string; children: JSX.Element }) {
  const shell = useShell();
  return <button type="button" class="gl-source" aria-current={shell.state.section === props.section ? "page" : undefined} onClick={() => shell.choose(props.section)}>
    {props.children}<span>{props.label}</span>
  </button>;
}

function Sidebar() {
  const shell = useShell();
  return <nav class="gl-sidebar gl-surface" aria-label="Sources">
    <Glass />
    <div class="gl-traffic">
      <button type="button" class="gl-light" data-light="close" aria-label="Close" onClick={() => window.close()} />
      <button type="button" class="gl-light" data-light="minimize" aria-label="Minimize" onClick={() => void window.minimize()} />
      <button type="button" class="gl-light" data-light="zoom" aria-label="Zoom" onClick={() => void window.toggleMaximize()} />
    </div>
    <div class="gl-sidebar-scroll">
      <h3 class="gl-source-header">Library</h3>
      <Source section="all" label="All Games"><img class="gl-source-icon" src={Systems.collection.smart} alt="" /></Source>
      <Source section="favorites" label="Favorites"><Icon name="starred" color={ACCENT} class="gl-source-icon" /></Source>
      <Source section="recent" label="Recently Played"><Icon name="clock" color={ACCENT} class="gl-source-icon" /></Source>
      <Show when={shell.state.platforms.length}>
        <h3 class="gl-source-header">Consoles</h3>
        <For each={shell.state.platforms}>{platform =>
          <Source section={`platform:${platform}`} label={platformName(platform)}><SystemIcon platform={platform} class="gl-source-icon" /></Source>}</For>
      </Show>
    </div>
  </nav>;
}

function Toolbar(props: { count: number }) {
  const shell = useShell();
  const tint = (on: boolean) => on ? ACCENT : undefined;
  return <header class="gl-toolbar">
    <div class="gl-heading">
      <h1>{sectionTitle(shell.state.section)}</h1>
      <small>{props.count === 1 ? "1 game" : `${props.count} games`}</small>
    </div>
    <div class="gl-spacer" />
    <div class="gl-capsule gl-surface">
      <Glass />
      <Button tone="bare" icon="grid" title="Grid" iconColor={tint(shell.state.mode === "grid")} pressed={shell.state.mode === "grid"} onClick={() => shell.view("grid", shell.state.scale)} />
      <Button tone="bare" icon="list" title="List" iconColor={tint(shell.state.mode === "list")} pressed={shell.state.mode === "list"} onClick={() => shell.view("list", shell.state.scale)} />
    </div>
    <div class="gl-capsule gl-surface">
      <Glass />
      <Button tone="bare" icon="minus" title="Smaller" onClick={() => shell.view(shell.state.mode, shell.state.scale - 0.2)} />
      <Button tone="bare" icon="plus" title="Larger" onClick={() => shell.view(shell.state.mode, shell.state.scale + 0.2)} />
    </div>
    <label class="gl-capsule gl-search gl-surface">
      <Glass />
      <Icon name="search" color="rgba(245, 245, 247, 0.6)" />
      <input type="text" placeholder="Search" aria-label="Search" value={shell.state.search} onInput={event => shell.search(event.currentTarget.value)} />
    </label>
    <div class="gl-capsule gl-surface">
      <Glass />
      <Button tone="bare" icon="settings" title="Settings" onClick={() => shell.update("settings", true)} />
    </div>
  </header>;
}

function useOpen(game: () => LibraryEntry) {
  const shell = useShell();
  let pointer = false, armed = false;
  return {
    onMouseDown: (event: MouseEvent) => { pointer = true; armed = document.activeElement === event.currentTarget; },
    onClick: (event: MouseEvent) => {
      const launch = !pointer || armed;
      pointer = armed = false;
      if (launch) void shell.open(game(), "launch");
      else (event.currentTarget as HTMLElement).focus();
    },
    onContextMenu: (event: MouseEvent) => { event.preventDefault(); void shell.open(game(), "details"); },
  };
}

function Cover(props: { game: LibraryEntry; size: number }) {
  const box = () => {
    const ratio = props.game.artworkRatio ?? 0.72;
    return ratio >= 1 ? { width: props.size, height: props.size / ratio } : { width: props.size * ratio, height: props.size };
  };
  return <Show when={props.game.artwork} fallback={
    <div class="gl-placeholder" style={{ width: `${box().width}px`, height: `${box().height}px` }}><SystemIcon platform={props.game.platform} class="gl-placeholder-icon" /></div>}>
    {src => <img class="gl-cover" src={src()} alt="" style={{ width: `${box().width}px`, height: `${box().height}px` }} />}
  </Show>;
}

function Tile(props: { game: LibraryEntry; first: boolean }) {
  const shell = useShell();
  const size = () => Math.round(CELL * shell.state.scale);
  const open = useOpen(() => props.game);
  return <button type="button" class="gl-tile" data-path={props.game.path} data-autofocus={props.first || undefined} style={{ width: `${size() + 24}px` }} {...open}>
    <div class="gl-art" style={{ height: `${size()}px` }}><Cover game={props.game} size={size()} /></div>
    <span class="gl-tile-title">{props.game.name}</span>
    <Show when={!shell.state.section.startsWith("platform:")}><small class="gl-tile-caption">{platformName(props.game.platform)}</small></Show>
  </button>;
}

function Line(props: { game: LibraryEntry; first: boolean }) {
  const shell = useShell();
  const open = useOpen(() => props.game);
  const played = () => { const at = shell.lastPlayed(props.game.path); return at ? new Date(at).toLocaleDateString() : "—"; };
  return <button type="button" class="gl-line" data-path={props.game.path} data-autofocus={props.first || undefined} {...open}>
    <SystemIcon platform={props.game.platform} class="gl-line-icon" />
    <span class="gl-line-name">{props.game.name}</span>
    <span class="gl-line-system">{platformName(props.game.platform)}</span>
    <span class="gl-line-played">{played()}</span>
  </button>;
}

function Empty() {
  const shell = useShell();
  return <div class="gl-empty">
    <img src={Systems.app} alt="" />
    <h2>{shell.state.search ? "No Results" : shell.state.section === "favorites" ? "No Favorites" : "No Games"}</h2>
    <p>{shell.state.search ? `Nothing matches “${shell.state.search}”.` : "Add a folder of games in Settings to fill your library."}</p>
    <Show when={!shell.state.search}><Button tone="prominent" icon="folder" iconColor="#ffffff" label="Open Settings" onClick={() => shell.update("settings", true)} /></Show>
  </div>;
}

function Details() {
  const shell = useShell();
  const game = createMemo(() => shell.state.games.find(entry => entry.path === shell.state.details));
  const [record, { mutate }] = createResource(() => shell.state.details, async path => {
    const launchable = await window.Polymer.library.launchables.find(path);
    const id = launchable ? launchable.parentBinaryId ?? launchable.binaryId : null;
    const found = id ? await window.Polymer.library.games.get(id) : null;
    const favorite = found?.metadata.some(item => item.key === "user.favorite" && item.data.kind === "scalar" && String(item.data.value) === "true") ?? false;
    return { id, favorite };
  });
  const toggle = () => {
    const current = record();
    if (!current?.id) return;
    mutate({ ...current, favorite: !current.favorite });
    void window.Polymer.library.metadata.set(current.id, "user.favorite", current.favorite ? null : true)
      .then(() => { if (shell.state.section === "favorites") shell.library.setQuery(shell.query()); }, shell.fail);
  };
  const emulators = () => (shell.state.draft?.candidates ?? []).map(candidate => ({ value: candidate.id, label: candidate.id }));
  const played = () => { const at = shell.state.details && shell.lastPlayed(shell.state.details); return at ? new Date(at).toLocaleString() : "Never"; };
  return <Sheet open={!!shell.state.details} title={game()?.name ?? shell.state.draft?.name ?? "Game"} class="gl-details" onClose={() => shell.closeDetails()}
    onAction={action => { if (action.type !== "confirm") return false; void shell.launch(); return true; }}
    buttons={<>
      <Button icon={record()?.favorite ? "starred" : "star"} iconColor={record()?.favorite ? "#ffcc00" : undefined} label={record()?.favorite ? "Favorited" : "Favorite"} onClick={toggle} />
      <div class="gl-spacer" />
      <Button action="back" label="Close" onClick={() => shell.closeDetails()} />
      <Button tone="prominent" icon="play" iconColor="#ffffff" label="Play" data-autofocus onClick={() => void shell.launch()} />
    </>}>
    <div class="gl-details-body">
      <Show when={game()}>{entry => <div class="gl-details-art"><Cover game={entry()} size={220} /></div>}</Show>
      <div class="gl-details-info">
        <Row icon="gamepad" label={platformName(game()?.platform ?? shell.state.draft?.platform ?? "")} caption="System" />
        <Row icon="clock" label={played()} caption="Last played" />
        <Show when={shell.state.draft} fallback={<Row icon="refresh" label="Preparing…" caption="Emulator" />}>{draft =>
          <Picker label="Emulator" value={draft().selectedEmulator} options={emulators()} onChange={value => shell.selectEmulator(value)} />}</Show>
        <Row icon="folder" label={decodeURI(shell.state.details ?? "")} caption="File" />
      </div>
    </div>
  </Sheet>;
}

export function LibraryPage() {
  const shell = useShell();
  const games = createMemo(() => shell.visible());
  const focused = () => {
    const path = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-path]")?.dataset.path;
    return games().find(game => game.path === path);
  };
  return <Page class="gl-library" focusWhen={() => shell.state.section} onAction={action => {
    if (action.type === "pause") { shell.update("settings", true); return true; }
    if (action.type !== "details" && action.type !== "option") return false;
    const game = focused();
    if (game) void shell.open(game, "details");
    return !!game;
  }}>
    <div class="gl-content">
      <Show when={games().length} fallback={<Empty />}>
        <Show when={shell.state.mode === "grid"} fallback={
          <div class="gl-table">
            <div class="gl-table-head"><span class="gl-line-icon" /><span class="gl-line-name">Name</span><span class="gl-line-system">System</span><span class="gl-line-played">Last Played</span></div>
            <For each={games()}>{(game, index) => <Line game={game} first={index() === 0} />}</For>
          </div>}>
          <div class="gl-grid"><For each={games()}>{(game, index) => <Tile game={game} first={index() === 0} />}</For></div>
        </Show>
      </Show>
    </div>
    <div class="gl-edge" />
    <Sidebar />
    <Toolbar count={games().length} />
    <Details />
    <SettingsSheet />
  </Page>;
}
