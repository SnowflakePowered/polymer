import { For, Match, Show, Switch, createEffect, createMemo, createSignal, onCleanup, untrack } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { JSX } from "@solidjs/web";
import { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import type { Job } from "@polymer-fe/frontend";
import { active, pending, useJobs } from "@polymer-fe/solid/jobs";
import { useUserInfo } from "@polymer-fe/solid/settings";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { platformName, useShell, type Section } from "../app/shell";
import { ACCENT, Button, ContextMenu, ControlGlass, Dropdown, Icon, Page, Row, Slider, SYMBOLS, Toggle, TrafficLights, MACOS, controlGlass } from "../ui/controls";
import type { ConfigurationLayoutOption } from "@polymer-fe/frontend";
import { Systems } from "../ui/systems";
import { SettingsPage } from "./SettingsPage";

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
  return <button type="button" class="gl-source" aria-current={shell.state.section === props.section ? "page" : undefined} onClick={() => { shell.update(state => { state.activity = false; }); shell.choose(props.section); }}>
    {props.children}<span>{props.label}</span>
  </button>;
}

function Sidebar() {
  const shell = useShell();
  const jobs = useJobs();
  const working = () => jobs().filter(job => active(job) || pending(job));
  return <nav class="gl-sidebar" data-away={!!shell.state.details || shell.state.settings || shell.state.activity || undefined} data-jobs={working().length || undefined} aria-label="Sources">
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
    <Show when={working()[0]}>{first =>
      <button type="button" class="gl-jobs" aria-current={shell.state.activity ? "page" : undefined} onClick={() => { shell.closeDetails(); shell.update(state => { state.settings = false; }); shell.update(state => { state.activity = true; }); }}>
        <Icon name="refresh" color={ACCENT} class="gl-jobs-icon" />
        <span class="gl-jobs-text">
          <span>{first().title}</span>
          <small>{working().length > 1 ? `and ${working().length - 1} more` : first().message ?? JOB_STATES[first().state]}</small>
          <Progress job={first()} />
        </span>
      </button>}
    </Show>
    <TrafficLights window={window} />
  </nav>;
}

const JOB_STATES: Record<Job["state"], string> = {
  queued: "Waiting", running: "In progress", paused: "Paused", completed: "Done", partial: "Partly done", failed: "Failed", cancelled: "Cancelled",
};

function Progress(props: { job: Job }) {
  return <Show when={props.job.total}>{total =>
    <span class="gl-progress"><span style={{ width: `${Math.min(100, (props.job.completed ?? 0) / total() * 100)}%` }} /></span>}
  </Show>;
}

function Activity() {
  const shell = useShell();
  const jobs = useJobs();
  const working = () => jobs().filter(job => active(job) || pending(job));
  return <div class="gl-activity">
    <Show when={working().length} fallback={<p class="gl-activity-empty">Nothing is in progress.</p>}>
      <For each={working()}>{job =>
        <div class="gl-job">
          <span class="gl-job-text">
            <strong>{job.title}</strong>
            <small>{job.message ?? JOB_STATES[job.state]}</small>
            <Progress job={job} />
          </span>
          <Show when={pending(job)}><Button label="Cancel" onClick={() => void window.Polymer.jobs.cancel(job.id).catch(shell.fail)} /></Show>
        </div>}
      </For>
    </Show>
  </div>;
}

function Toolbar(props: { count: number }) {
  const shell = useShell();
  const tint = (on: boolean) => on ? ACCENT : undefined;
  const account = useUserInfo();
  const subpage = () => !!shell.state.details || shell.state.settings || shell.state.activity;
  const back = () => shell.state.details ? shell.closeDetails() : shell.update(state => { state[shell.state.settings ? "settings" : "activity"] = false; });
  return <header class="gl-toolbar">
    <Show when={subpage()} fallback={<div class="gl-heading">
      <h1>{sectionTitle(shell.state.section)}</h1>
      <small>{props.count === 1 ? "1 game" : `${props.count} games`}</small>
    </div>}>
      <Button class="gl-round" icon="left" title="Back" onClick={back} />
      <Show when={shell.state.settings && !shell.state.details}><div class="gl-heading"><h1>Settings</h1></div></Show>
      <Show when={shell.state.activity && !shell.state.details && !shell.state.settings}><div class="gl-heading"><h1>Activity</h1></div></Show>
    </Show>
    <div class="gl-spacer" />
    <Show when={!subpage()}>
      <Button class="gl-round" icon={shell.state.mode === "grid" ? "list" : "grid"} title={shell.state.mode === "grid" ? "List" : "Grid"}
        onClick={() => shell.view(shell.state.mode === "grid" ? "list" : "grid", shell.state.scale)} />
      <div class="gl-size">
        <Icon name="tile" color="#f5f5f799" class="gl-size-small" />
        <Slider label="Size" value={shell.state.scale} min={0.6} max={2} step={0.1} onChange={scale => shell.view(shell.state.mode, scale)} />
        <Icon name="tile" color="#f5f5f799" />
      </div>
    </Show>
    <label class="gl-search" data-glass={controlGlass()}>
      <ControlGlass />
      <Icon name="search" color="#f5f5f799" />
      <input type="text" placeholder="Search" aria-label="Search" value={shell.state.search} onInput={event => shell.search(event.currentTarget.value)} />
    </label>
    <Show when={!subpage()}><Button class="gl-round" icon="settings" title="Settings" iconColor={tint(false)} onClick={() => shell.openSettings()} /></Show>
    <Show when={account()?.avatarUrl}>{avatar => <img class="gl-avatar" src={avatar()} alt={account()!.username} title={account()!.username} />}</Show>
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
    onContextMenu: (event: MouseEvent) => { event.preventDefault(); if (!MACOS) setMenu({ game: game(), x: event.clientX, y: event.clientY }); },
    "data-native-context-menu": MACOS || undefined,
  };
}

const GAME_ACTIONS = [{ value: "settings", label: "Settings", icon: "settings" }, { value: "rescrape", label: "Refresh Metadata", icon: "sync" }] as const;
const [menu, setMenu] = createSignal<{ game: LibraryEntry; x: number; y: number } | null>(null);

function useGameAction() {
  const shell = useShell();
  const rescrape = async (game: LibraryEntry) => {
    const launchable = await window.Polymer.library.launchables.find(game.path);
    if (launchable) await window.Polymer.scraping.start(launchable.parentBinaryId ?? launchable.binaryId);
  };
  return (game: LibraryEntry, action: string) => action === "settings" ? void shell.open(game, "details") : void rescrape(game).catch(shell.fail);
}

function GameMenu(props: { game: LibraryEntry }) {
  const run = useGameAction();
  return <Show when={MACOS}>
    <select class="gl-context-menu" aria-label={`${props.game.name} actions`} value="" onChange={event => run(props.game, event.currentTarget.value)}>
      <For each={GAME_ACTIONS}>{action => <option value={action.value} data-icon={`symbol:${SYMBOLS[action.icon]}?color=%23ffffff`}>{action.label}</option>}</For>
    </select>
  </Show>;
}

function GameContextMenu() {
  const run = useGameAction();
  return <Show when={menu()}>{open => <ContextMenu x={open().x} y={open().y} label={`${open().game.name} actions`} items={GAME_ACTIONS}
    onChoose={action => run(open().game, action)} onClose={() => setMenu(null)} />}</Show>;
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

function Tile(props: { game: LibraryEntry; first: boolean; scale: number }) {
  const shell = useShell();
  const size = () => Math.round(CELL * props.scale);
  const open = useOpen(() => props.game);
  return <button type="button" class="gl-tile" data-path={props.game.path} data-autofocus={props.first || undefined} style={{ width: `${size() + 24}px` }} {...open}>
    <GameMenu game={props.game} />
    <div class="gl-art" style={{ height: `${size()}px` }}><Cover game={props.game} size={size()} /></div>
    <span class="gl-tile-title"><Show when={props.game.suspended}>{suspended => <span class="gl-suspended" title={`Suspended in ${emulatorName(suspended().emulator)} ${suspended().version}`}><Icon name="pause" color={ACCENT} /></span>}</Show>{props.game.name}</span>
    <Show when={!shell.state.section.startsWith("platform:")}><small class="gl-tile-caption">{platformName(props.game.platform)}</small></Show>
  </button>;
}

function Line(props: { game: LibraryEntry; first: boolean }) {
  const shell = useShell();
  const open = useOpen(() => props.game);
  const played = () => { const at = shell.lastPlayed(props.game.path); return at ? new Date(at).toLocaleDateString() : "—"; };
  return <button type="button" class="gl-line" data-path={props.game.path} data-autofocus={props.first || undefined} {...open}>
    <GameMenu game={props.game} />
    <SystemIcon platform={props.game.platform} class="gl-line-icon" />
    <span class="gl-line-name"><Show when={props.game.suspended}>{suspended => <span class="gl-suspended" title={`Suspended in ${emulatorName(suspended().emulator)} ${suspended().version}`}><Icon name="pause" color={ACCENT} /></span>}</Show>{props.game.name}</span>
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
    <Show when={!shell.state.search}><Button tone="prominent" icon="folder" iconColor="#ffffff" label="Open Settings" onClick={() => shell.openSettings()} /></Show>
  </div>;
}

type OptionValue = boolean | number | string | null;

function OptionRow(props: { option: ConfigurationLayoutOption; value: OptionValue; onChange(value: OptionValue): void }) {
  const option = () => props.option;
  const ranged = () => option().min !== undefined && option().max !== undefined && option().max! - option().min! <= 100;
  const label = (value: number) => option().choices?.find(choice => choice.key === String(value))?.label ?? String(value);
  return <Row label={option().title} caption={option().description}>
    <Switch fallback={<input class="gl-field" aria-label={option().title} value={String(props.value ?? "")} onChange={event => props.onChange(event.currentTarget.value)} />}>
      <Match when={option().type === "bool"}><Toggle label={option().title} checked={Boolean(props.value)} onChange={props.onChange} /></Match>
      <Match when={option().type === "select"}><Dropdown label={option().title} value={String(props.value ?? "")}
        options={(option().choices ?? []).map(choice => ({ value: choice.key, label: choice.label }))} onChange={props.onChange} /></Match>
      <Match when={option().type === "int" && ranged()}><Slider label={option().title} value={Number(props.value ?? 0)} min={option().min!} max={option().max!} format={label} onChange={props.onChange} /></Match>
      <Match when={option().type === "int" || option().type === "float"}><input class="gl-field" type="number" aria-label={option().title} value={Number(props.value ?? 0)}
        min={option().min} max={option().max} step={option().type === "int" ? 1 : "any"} onChange={event => props.onChange(Number(event.currentTarget.value))} /></Match>
    </Switch>
  </Row>;
}

function Achievements(props: { path: string }) {
  const library = new LibraryAchievements(window.Polymer);
  const [version, setVersion] = createSignal(0);
  onCleanup(library.onChange(() => setVersion(value => value + 1)));
  const [game] = createResource(() => ({ path: props.path, version: version() }), ({ path }) => library.load(path));
  return <Show when={game()}>{set => <section class="gl-achievements">
    <h2>Achievements <span>{set().completion.unlocked} of {set().completion.total} earned</span></h2>
    <For each={set().achievements}>{achievement => <div class={["gl-achievement", { "gl-achievement-locked": !achievement.unlocked }]} tabindex={0}>
      <img src={achievement.unlocked ? achievement.badgeUrl : achievement.badgeLockedUrl} alt="" />
      <div class="gl-achievement-text">
        <strong>{achievement.title}</strong>
        <p>{achievement.description}</p>
        <Show when={achievement.unlocked}>{unlocked => <p class="gl-achievement-date">Earned {new Date(unlocked().at).toLocaleDateString()}{unlocked().hardcore ? " · Hardcore" : ""}</p>}</Show>
      </div>
      <span class="gl-achievement-points">{achievement.points}</span>
    </div>}</For>
  </section>}</Show>;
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
  const emulators = () => (shell.state.draft?.candidates ?? []).map(candidate => ({ value: candidate.id, label: emulatorName(candidate.id) }));
  const played = () => { const at = shell.state.details && shell.lastPlayed(shell.state.details); return at ? new Date(at).toLocaleString() : "Never"; };
  const name = () => game()?.name ?? shell.state.draft?.name ?? "Game";
  const platform = () => game()?.platform ?? shell.state.draft?.platform ?? "";
  return <section class="gl-subpage gl-details">
    <div class="gl-details-hero">
      <div class="gl-details-art"><Show when={game()}>{entry => <Cover game={entry()} size={260} />}</Show></div>
      <div class="gl-details-heading">
        <h1>{name()}</h1>
        <p class="gl-details-system">{platformName(platform())}</p>
        <div class="gl-spacer" />
        <div class="gl-details-actions">
          <button type="button" class="gl-play" data-autofocus onClick={() => void shell.launch()}><Icon name="play" color="#000000" /><span>Play</span></button>
          <Button class="gl-round" icon={record()?.favorite ? "starred" : "star"} iconColor={record()?.favorite ? "#ffcc00" : undefined} title={record()?.favorite ? "Favorited" : "Favorite"} onClick={toggle} />
        </div>
      </div>
    </div>
    <div class="gl-details-info">
      <Show when={shell.state.draft} fallback={<Row icon="refresh" label="Preparing…" caption="Emulator" />}>{draft =>
        <Row label="Emulator"><Dropdown label="Emulator" value={draft().selectedEmulator} options={emulators()} onChange={value => shell.selectEmulator(value)} /></Row>}</Show>
      <Row icon="folder" label={decodeURI(shell.state.details ?? "")} caption="File" />
    </div>
    <p class="gl-details-summary">Last played {played()}</p>
    <For each={shell.emulator()?.configuration?.groups ?? []}>{group => <div class="gl-details-group">
      <h2>{group.title}</h2>
      <Show when={group.description}><p class="gl-details-summary">{group.description}</p></Show>
      <For each={group.options}>{option => <OptionRow option={option} value={shell.emulator()?.userConfiguration?.[group.key]?.[option.key] ?? option.default}
        onChange={value => shell.configure(group.key, option.key, value)} />}</For>
    </div>}</For>
    <Show when={shell.state.details}>{path => <Achievements path={path()} />}</Show>
  </section>;
}

export function LibraryPage() {
  const shell = useShell();
  const games = createMemo(() => shell.visible());
  const [scale, setScale] = createSignal(untrack(() => shell.state.scale));
  createEffect(() => shell.state.scale, target => {
    const from = untrack(scale);
    const started = performance.now();
    let frame = 0;
    const step = () => {
      const t = Math.min((performance.now() - started) / 200, 1);
      setScale(from + (target - from) * (1 - (1 - t) ** 3));
      if (t < 1) frame = requestAnimationFrame(step);
    };
    step();
    return () => cancelAnimationFrame(frame);
  }, { defer: true });
  const focused = () => {
    const path = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-path]")?.dataset.path;
    return games().find(game => game.path === path);
  };
  return <Page class="gl-library" focusWhen={() => [shell.state.section, shell.state.details, shell.state.settings, shell.state.activity]} onAction={action => {
    if (action.type === "back" && shell.state.details) { shell.closeDetails(); return true; }
    if (action.type === "back" && shell.state.settings) { shell.update(state => { state.settings = false; }); return true; }
    if (action.type === "back" && shell.state.activity) { shell.update(state => { state.activity = false; }); return true; }
    if (shell.state.settings && (action.type === "previous" || action.type === "next")) { SettingsPage.step(action.type === "next" ? 1 : -1); return true; }
    if (action.type === "pause") { if (shell.state.settings) shell.update(state => { state.settings = false; }); else shell.openSettings(); return true; }
    if (action.type !== "details" && action.type !== "option") return false;
    const game = focused();
    if (game) void shell.open(game, "details");
    return !!game;
  }}>
    <GameContextMenu />
    <div class="gl-content">
      <Show when={!shell.state.details} fallback={<Details />}>
      <Show when={!shell.state.settings} fallback={<SettingsPage />}>
      <Show when={!shell.state.activity} fallback={<Activity />}>
      <Show when={games().length} fallback={<Empty />}>
        <Show when={shell.state.mode === "grid"} fallback={
          <div class="gl-table">
            <div class="gl-table-head"><span class="gl-line-icon" /><span class="gl-line-name">Name</span><span class="gl-line-system">System</span><span class="gl-line-played">Last Played</span></div>
            <For each={games()}>{(game, index) => <Line game={game} first={index() === 0} />}</For>
          </div>}>
          <div class="gl-grid"><For each={games()}>{(game, index) => <Tile game={game} first={index() === 0} scale={scale()} />}</For></div>
        </Show>
      </Show>
      </Show>
      </Show>
      </Show>
    </div>
    <Sidebar />
    <Toolbar count={games().length} />
  </Page>;
}
