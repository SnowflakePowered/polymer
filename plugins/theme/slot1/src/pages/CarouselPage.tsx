import { For, Show, createEffect, createMemo, createSignal, onCleanup, onSettled, untrack } from "solid-js";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { platformShortName } from "@polymer-fe/frontend/platform";
import { useShell } from "../app/shell";
import { ActionButton, Glyph, Icon, Page } from "../ui/controls";
import { CartStage, type Spacing } from "../ui/cart";
import { usePlayers } from "@polymer-fe/solid/controllers";
import { useDeviceStatus } from "@polymer-fe/solid/device-status";
import { useNavigation } from "@polymer-fe/solid/navigation";
import { useUserInfo } from "@polymer-fe/solid/settings";
import { AppDrawer } from "./AppDrawer";

const wrap = (value: number, count: number) => ((value % count) + count) % count;

function Clock() {
  const shell = useShell();
  const [now, setNow] = createSignal(new Date());
  const timer = setInterval(() => setNow(new Date()), 1000);
  onCleanup(() => clearInterval(timer));
  const time = () => now().toLocaleTimeString([], {
    hour: shell.state.appearance.hours24 ? "2-digit" : "numeric", minute: "2-digit", second: shell.state.appearance.seconds ? "2-digit" : undefined, hour12: !shell.state.appearance.hours24,
  });
  return <div class="sk-pill">{time()}</div>;
}

function Battery() {
  const status = useDeviceStatus();
  const level = () => status().battery?.level ?? null;
  return <Show when={level() !== null}><span>{Math.round(level()! * 100)}%</span></Show>;
}

function Account() {
  const account = useUserInfo();
  return <Show when={account()}>{user => <div class="sk-pill sk-account"><Show when={user().avatarUrl}>{avatar => <img src={avatar()} alt="" />}</Show><span>{user().username}</span></div>}</Show>;
}

function Status(props: { count: number }) {
  const shell = useShell();
  const players = usePlayers();
  const connected = () => players().filter(player => player.controller).length;
  return <div class="sk-pill"><Show when={shell.state.appearance.battery}><Battery /></Show><span>{props.count}</span><Icon name="library" /><span>{connected()}</span><Icon name="gamepad" /></div>;
}

function PlatformSelect() {
  const shell = useShell();
  const platforms = () => shell.state.platforms;
  const index = () => platforms().indexOf(shell.state.platform ?? "");
  const name = (offset: number) => platformShortName(platforms()[wrap(index() + offset, platforms().length)]).toUpperCase();
  let track!: HTMLDivElement;
  createEffect(index, (next, previous) => {
    if (previous === undefined || previous < 0 || next < 0 || platforms().length < 2) return;
    const direction = wrap(next - previous, platforms().length) === 1 ? 1 : -1;
    const current = track.querySelector<HTMLElement>("[aria-current]")!;
    const last = track.querySelector<HTMLElement>(`[data-offset="${-direction}"]`)!;
    const distance = (current.offsetWidth + last.offsetWidth) / 2 + track.clientHeight * 10 / 69;
    const start = performance.now();
    let frame = 0;
    const slide = (now: number) => {
      const elapsed = Math.max(0, now - start);
      const remaining = elapsed < 300 ? 2 ** (-elapsed / 30) : 0;
      track.style.left = `${direction * distance * remaining}px`;
      current.style.opacity = String(1 - remaining / 2);
      last.style.opacity = String(0.5 + remaining / 2);
      if (remaining) frame = requestAnimationFrame(slide);
    };
    slide(start);
    return () => {
      cancelAnimationFrame(frame);
      track.style.left = current.style.opacity = last.style.opacity = "";
    };
  }, { defer: true });
  return <Show when={index() >= 0}><div class="sk-platforms">
    <button type="button" tabindex={-1} class="sk-platform-step" onClick={() => shell.stepPlatform(-1)}><Glyph action="previous" /></button>
    <div class="sk-platform-window"><div class="sk-platform-track" ref={track}>
      <div class="sk-platform-side"><span>{name(-2)}</span><span data-offset="-1">{name(-1)}</span></div>
      <span aria-current="true">{name(0)}</span>
      <div class="sk-platform-side"><span data-offset="1">{name(1)}</span><span>{name(2)}</span></div>
    </div></div>
    <button type="button" tabindex={-1} class="sk-platform-step" onClick={() => shell.stepPlatform(1)}><Glyph action="next" /></button>
  </div></Show>;
}

function PlatformModels() {
  const shell = useShell();
  createEffect(() => shell.state.platform, platform => {
    if (!platform) return;
    const timer = setTimeout(() => {
      const { platforms, selected, search } = shell.state;
      const index = platforms.indexOf(platform);
      if (index < 0 || search) return;
      for (const offset of [-1, 1]) {
        const id = platforms[wrap(index + offset, platforms.length)];
        if (id === platform || id === "Favorites") continue;
        void window.Polymer.library.games.list({ platforms: [id], sort: "title", offset: selected[id] ?? 0, limit: 1, metadataKeys: [] })
          .then(({ games }) => {
            const path = games[0]?.launchables[0]?.uri;
            if (path) return shell.library.showcase(path);
          }).catch(() => {});
      }
    }, 350);
    return () => clearTimeout(timer);
  });
  const models = createMemo(() => {
    const { platforms, platform } = shell.state;
    const index = platforms.indexOf(platform ?? "");
    const sources = new Set<string>();
    if (index < 0) return [];
    for (const offset of [0, -1, 1]) {
      const id = platforms[wrap(index + offset, platforms.length)];
      if (id === "Favorites") continue;
      sources.add(CartStage.model(id, {}).src);
      sources.add(CartStage.model(id, { scan: true, ratio: 1 }).src);
    }
    return [...sources];
  });
  return <div class="sk-preload" aria-hidden="true">
    <For each={models()}>{src => <model-viewer src={src} />}</For>
  </div>;
}

function Cart(props: { slot: number; game: LibraryEntry; position: () => number; spacing: Spacing; entry: number | null; parked: boolean; time: () => number; idle: () => number; turn: () => [number, number]; selected: boolean }) {
  const shell = useShell();
  const label = CartStage.label(shell.library, () => props.game);
  const model = createMemo(() => CartStage.model(props.game.platform, label()));
  const inserted = createMemo<number | undefined>(start =>
    props.selected && shell.state.inserting === props.game.path ? start ?? untrack(props.time) : undefined);
  const pose = createMemo(() => {
    const start = inserted();
    if (start !== undefined && shell.download()) return CartStage.downloading(props.game.platform, props.time());
    if (start !== undefined) return CartStage.inserting(props.game.platform, start, props.time() - start);
    const offset = props.slot - props.position();
    if (props.parked) return CartStage.pose(offset, 0, undefined, { layout: 1, selected: 1 });
    return CartStage.pose(offset, Math.abs(offset) < 0.5 ? props.idle() : 0, props.selected ? props.turn() : undefined, props.spacing, props.entry ?? 0, window.innerWidth / shell.state.unit);
  });
  const orbit = createMemo(() => pose().orbit);
  const orientation = createMemo(() => pose().orientation);
  const transform = createMemo(() => `translate(${(pose().x * shell.state.unit).toFixed(1)}px, ${(pose().y * shell.state.unit).toFixed(1)}px) scale(${(pose().zoom / CartStage.density).toFixed(5)})`);
  const pixels = createMemo(() => CartStage.box * shell.state.unit * CartStage.density);
  const size = createMemo(() => `${pixels().toFixed(1)}px`);
  const margin = createMemo(() => `${(-pixels() / 2).toFixed(1)}px`);
  const layer = createMemo(() => String(200 - Math.round(Math.abs(props.slot - props.position()) * 10)));
  const opacity = createMemo(() => props.parked || props.entry === null || label().pending ? 0 : 1);
  return <model-viewer class="sk-cart" src={model().src} {...CartStage.bindings(model(), label(), CartStage.look(props.game.path))} field-of-view="20deg"
    camera-orbit={orbit()} orientation={orientation()} style={{ transform: transform(), opacity: opacity(), "z-index": layer(), width: size(), height: size(), "margin-left": margin(), "margin-top": margin() }} />;
}

function Search(props: { onClose(): void }) {
  const shell = useShell();
  const navigation = useNavigation();
  let input!: HTMLInputElement;
  onSettled(() => void requestAnimationFrame(() => {
    input.focus();
    if (navigation.origin() === "controller") navigation.fields.open(input);
  }));
  return <div class="sk-search" role="search">
    <Icon name="search" />
    <input ref={input} type="search" aria-label="Search" placeholder="Search titles" value={shell.state.search} onInput={event => shell.search(event.currentTarget.value)} />
    <button type="button" tabindex={-1} class="sk-search-close" onClick={() => props.onClose()}><Glyph action="back" /></button>
  </div>;
}

export function CarouselPage() {
  const shell = useShell();
  const hidden = createMemo(() => new Set(shell.state.hidden.flatMap(item => item.paths)));
  const games = createMemo(() => shell.state.games.filter(entry => !hidden().has(entry.path)));
  const [target, setTarget] = createSignal(0);
  const [position, setPosition] = createSignal(0);
  const [compact, changeCompact] = createSignal(false);
  const [packing, setPacking] = createSignal<Spacing>({ layout: 0, selected: 0 });
  const [entered, setEntered] = createSignal<number | null>(null);
  let transition: { from: Spacing; start: number } | undefined;
  let drag: { id: number; x: number; y: number; offset: number; axis?: "x" | "y" } | undefined;
  const time = CartStage.clock();
  const [idle, setIdle] = createSignal(0);
  const turn = CartStage.turning(time, true);
  const count = () => games().length;
  const selected = () => count() ? games()[wrap(target(), count())] : undefined;
  const entry = createMemo(() => {
    const start = entered();
    return start === null ? null : Math.min(0.6, Math.max(0, time() - start));
  });
  const setCompact = (enabled: boolean) => {
    if (enabled === compact()) return;
    setEntered(-1);
    transition = { from: packing(), start: performance.now() };
    changeCompact(enabled);
  };
  const loadedPlatform = createMemo(() => {
    const platform = shell.state.platform;
    const first = games()[0];
    return first && (platform === "Favorites" || first.platform === platform) ? platform : null;
  });
  createEffect(loadedPlatform, platform => {
    const path = selected()?.path;
    if (!platform || !path) return;
    setEntered(null);
    let cancelled = false;
    void shell.library.showcase(path).catch(() => undefined).then(() => requestAnimationFrame(() => {
      if (!cancelled && entered() === null) setEntered(time());
    }));
    return () => { cancelled = true; };
  });
  createEffect(() => shell.state.platform, platform => {
    const index = platform ? untrack(() => shell.state.selected[platform] ?? 0) : 0;
    setTarget(index);
    setPosition(index);
  });
  onSettled(() => {
    let frame = 0, last = performance.now();
    const tick = (now: number) => {
      const delta = Math.min(0.1, (now - last) / 1000);
      last = now;
      if (transition) {
        const elapsed = (now - transition.start) / 1000;
        setPacking(CartStage.spacing(transition.from, compact(), elapsed));
        if (elapsed >= (compact() ? CartStage.compactDuration : CartStage.wideDuration)) transition = undefined;
      } else setIdle(value => value + delta);
      if (!drag?.axis) setPosition(value => {
        const remaining = target() - value;
        return Math.abs(remaining) < 0.002 ? target() : value + remaining * (1 - Math.exp(-delta * (compact() ? 26 : 12)));
      });
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  });
  const center = createMemo(() => Math.round(position()));
  const [aspect, setAspect] = createSignal(window.innerWidth / window.innerHeight);
  onSettled(() => {
    const resize = () => setAspect(window.innerWidth / window.innerHeight);
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  });
  const ready = createMemo(() => entry() === 0.6);
  const radius = createMemo(() => compact() || ready() ? Math.min(7, Math.floor((aspect() * 50 + 20) / 17.9 - 0.2)) : 2);
  const pool = createMemo(() => {
    const capacity = 2 * radius() + 1;
    const visible = shell.state.appearance.duplicateFill && count() ? capacity : Math.min(count(), capacity);
    return Array.from({ length: visible }, (_, i) => i);
  });
  const slot = (index: number) => {
    const length = pool().length;
    const first = center() - Math.floor(length / 2);
    return first + wrap(index - first, length);
  };
  const move = (step: number) => {
    if (!count()) return;
    setEntered(-1);
    const next = setTarget(value => value + step);
    shell.select(wrap(next, count()));
  };
  const [searching, setSearching] = createSignal(untrack(() => !!shell.state.search));
  const [appsOpen, setAppsOpen] = createSignal(false);
  const android = window.Polymer.android;
  const closeSearch = () => { setSearching(false); shell.search(""); };
  createEffect(() => shell.state.search, () => { setTarget(0); setPosition(0); }, { defer: true });
  const play = async () => {
    const game = selected();
    if (!game || shell.state.inserting) return;
    if (compact()) {
      setCompact(false);
      await new Promise(resolve => setTimeout(resolve, CartStage.wideDuration * 1000));
      if (selected()?.path !== game.path) return;
    }
    void shell.open(game, "launch");
  };
  const slide = (event: PointerEvent) => {
    if (!drag || event.pointerId !== drag.id || !count()) return;
    const dx = drag.x - event.clientX, dy = drag.y - event.clientY;
    const unit = Math.min(window.innerWidth / 1920, window.innerHeight / 1080);
    if (!drag.axis && Math.max(Math.abs(dx), Math.abs(dy)) < 24 * unit) return;
    drag.axis ??= Math.abs(dx) > Math.abs(dy) ? "x" : "y";
    if (drag.axis === "y" || pool().length < 2) return;
    setEntered(-1);
    const next = drag.offset + dx / (unit * (compact() ? 130 : 180));
    setPosition(next);
    if (Math.round(next) !== target()) move(Math.round(next) - target());
  };
  const release = (event: PointerEvent) => {
    if (!drag || event.pointerId !== drag.id) return;
    const { axis, x, y } = drag;
    drag = undefined;
    if (axis === "y" && Math.abs(y - event.clientY) > 0.08 * window.innerHeight) setCompact(y > event.clientY);
    if (axis || !count()) return;
    const dx = (x - window.innerWidth / 2) / shell.state.unit;
    const nearest = pool().map(slot).reduce((best, slot) => {
      const distance = (i: number) => Math.abs(CartStage.pose(i - position(), 0, undefined, packing()).x - dx);
      return distance(slot) < distance(best) ? slot : best;
    });
    const pose = CartStage.pose(nearest - position(), 0, undefined, packing());
    if (Math.hypot(dx - pose.x, (y - window.innerHeight / 2) / shell.state.unit - pose.y) > (compact() ? 22 : 32)) return;
    if (nearest === target()) void play();
    else move(nearest - target());
  };
  const inspect = () => { const game = selected(); if (game) void shell.open(game, "inspect"); };
  const lastPlayed = () => { const at = selected() && shell.lastPlayed(selected()!.path); return at ? `Last played ${new Date(at).toLocaleDateString()}` : undefined; };
  return <Page repeatDelay={count => count === 0 ? 500 : compact() ? 60 : 150} onAction={action => {
    if (shell.state.inserting) return true;
    if (action.type === "move") {
      if (action.direction === "left" || action.direction === "right") move(action.direction === "left" ? -1 : 1);
      else setCompact(action.direction === "up");
      return true;
    }
    if (action.type === "previous" || action.type === "next") { shell.stepPlatform(action.type === "previous" ? -1 : 1); return true; }
    if (action.type === "activate") { play(); return true; }
    if (action.type === "details") { inspect(); return true; }
    if (action.type === "option") { setSearching(true); return true; }
    if (action.type === "back" && searching()) { closeSearch(); return true; }
    if (action.type === "back" && compact()) { setCompact(false); return true; }
    if (action.type === "back" && android) { setAppsOpen(true); return true; }
    return false;
  }}>
    <div class="sk-stage" onPointerDown={event => {
      if (drag || shell.state.inserting) return;
      drag = { id: event.pointerId, x: event.clientX, y: event.clientY, offset: target() };
      event.currentTarget.setPointerCapture(event.pointerId);
    }} onPointerMove={slide} onPointerUp={release} onPointerCancel={() => { drag = undefined; }}>
      <For each={pool()}>{index => {
        const current = createMemo(() => slot(index));
        const game = createMemo(() => games()[wrap(current(), count())]);
        return <Show when={game()}>{item =>
          <Cart slot={current()} game={item()} position={position} spacing={packing()} entry={entry()} parked={!compact() && Math.abs(current() - center()) > 2}
            time={time} idle={idle} turn={turn} selected={current() === target()} />
        }</Show>;
      }}</For>
    </div>
    <Show when={selected()} fallback={<p class="sk-empty">{shell.state.search ? "No games match your search." : shell.state.games.length ? "Manage hidden games in Settings → Library." : "Add a game or folder in Settings → Library."}</p>}>{game =>
      <div class="sk-focus">
        <button type="button" tabindex={-1} class="sk-focus-name" onClick={play}><Glyph action="activate" /><Show when={game().suspended}><Icon name="pause" /></Show><Show when={shell.state.favorites.some(item => item.paths.includes(game().path))}><Icon name="star" color="#ffbd16" /></Show><span>{CartStage.look(game().path)?.name || game().name}</span></button>
        <Show when={game().suspended} fallback={<Show when={lastPlayed()}>{text => <span class="sk-focus-meta">{text()}</span>}</Show>}>{suspended => <span class="sk-focus-meta">Suspended in {emulatorName(suspended().emulator)} {suspended().version}</span>}</Show>
      </div>
    }</Show>
    <div class="sk-top"><div class="sk-top-group"><Clock /><Account /></div><Status count={count()} /></div>
    <PlatformSelect />
    <PlatformModels />
    <Show when={searching()}><Search onClose={closeSearch} /></Show>
    <div class="sk-bottom" style={{ visibility: appsOpen() ? "hidden" : "visible" }}>
      <ActionButton action="pause" icon="settings" label="Settings" onClick={() => shell.navigate("/settings")} />
      <Show when={android}><ActionButton class="sk-apps-open" action="back" label="Apps" onClick={() => setAppsOpen(true)} /></Show>
      <ActionButton action="option" icon="search" label="Search" onClick={() => setSearching(true)} />
      <div class="sk-spacer" />
      <ActionButton action="details" icon="info" label="Inspect" onClick={inspect} />
    </div>
    <Show when={appsOpen() && android}>{api => <AppDrawer android={api()} onClose={() => setAppsOpen(false)} />}</Show>
  </Page>;
}
