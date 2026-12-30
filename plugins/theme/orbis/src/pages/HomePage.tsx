import { For, Show, createEffect, createMemo, createSignal, onCleanup, onSettled, untrack, type ParentProps } from "solid-js";
import { useInputScope, useNavigation, type Direction, type InputAction } from "@polymer-fe/solid/navigation";
import { useShell } from "../app/shell";
import { ActionButton, CornerButton, Icon, TurnButton } from "../ui/controls";
import { useSounds } from "../ui/sounds";
import { BubbleFace, useItem } from "../ui/bubble";
import { FOLDER, FOLDER_SCALE, ROWS, SLOT_POSITIONS, nearestIn, neighbor } from "../home/control";
import { APPLICATIONS, HomeLayout, SLOTS, type Place } from "../home/layout";
import { WaveWallpaper, wallpaper } from "../home/wallpaper";
import { PagePicture } from "../home/picture";
import { span } from "../home/motion";
import { LiveArea } from "./LiveArea";
import { BubbleMenu, FolderName, WallpaperDialog } from "./HomeDialogs";
import { SearchButton, SearchPage } from "./SearchPage";

const SLOT_INDICES = Array.from({ length: SLOTS }, (_, slot) => slot);
const DOTS = 9;
type HomeDialog = { kind: "search" } | { kind: "wallpaper"; page: number } | { kind: "menu"; item: string } | { kind: "rename"; folder: string };
type SlotHost = { cursor: () => Place; setCursor(place: Place): void; activate(place: Place): void; show(dialog: HomeDialog): void; aside(on: boolean): void; beside: () => boolean };

function Drift(props: ParentProps<{ slot: number }>) {
  const home = useShell().home;
  let element!: HTMLSpanElement;
  onSettled(() => home.drift.attach(element, () => props.slot));
  return <span class="ob-drift" ref={element}>{props.children}</span>;
}

function Slot(props: { container: string; page: number; slot: number; host: SlotHost }) {
  const shell = useShell(), home = shell.home;
  const index = () => props.page * SLOTS + props.slot;
  const item = () => home.layout.slots(props.container)[index()] ?? null;
  const { app, game, name } = useItem(item);
  const present = () => !!item() && (HomeLayout.isFolder(item()) || HomeLayout.isSystem(item()) || !!app() || !!game());
  const place = () => ({ container: props.container, slot: index() });
  const reachable = () => home.container() === props.container && !home.view() && (!home.folder() || props.page === home.folderPage());
  const target = () => { const drop = home.drop(); return drop?.container === props.container && drop.slot === index() ? drop.onto && present() ? "onto" : "into" : undefined; };
  const lifted = () => home.held()?.item === item() && home.held()?.pointer;
  const state = () => item() && home.held()?.item === item() ? lifted() ? "lifted" : "held" : item() && home.opened() === item() ? "lifted" : game() && shell.state.closing === item() ? "closing" : undefined;
  const unfolding = () => { const at = home.unfolded() && present() && home.layout.find(home.unfolded()!); return at && at.container === props.container ? at : undefined; };
  const unfold = (at: Place) => {
    const grown = home.unfold.value(), scale = home.scale(), [x, y] = SLOT_POSITIONS[props.slot], [fromX, fromY] = SLOT_POSITIONS[at.slot];
    if (at.slot === props.slot) return `translate(${home.origin().map(value => `${(-value * grown / scale / 16).toFixed(3)}rem`).join(", ")}) scale(${(1 + (FOLDER.radius / FOLDER.bubble / scale - 1) * grown).toFixed(4)})`;
    const push = FOLDER.push * grown / scale / Math.hypot(x - fromX, y - fromY) / 16;
    return `translate(${((x - fromX) * push).toFixed(3)}rem, ${((y - fromY) * push).toFixed(3)}rem)`;
  };
  const shift = () => {
    const at = unfolding();
    if (at) return unfold(at);
    const from = home.held()?.from;
    if (target() !== "into" || !present() || from?.container !== props.container || Math.floor(from.slot / SLOTS) !== props.page) return "translate(0rem, 0rem)";
    return `translate(${(SLOT_POSITIONS[from.slot % SLOTS][0] - SLOT_POSITIONS[props.slot][0]) / 16}rem, ${(SLOT_POSITIONS[from.slot % SLOTS][1] - SLOT_POSITIONS[props.slot][1]) / 16}rem)`;
  };
  const position = () => ({ left: `${SLOT_POSITIONS[props.slot][0] / 16}rem`, top: `${SLOT_POSITIONS[props.slot][1] / 16}rem`, transform: shift(), transition: home.held()?.pointer && !unfolding() ? "transform .22s ease-out" : "none" });
  const turn = () => {
    const reach = SLOT_POSITIONS[props.slot][0] / 336, start = 0.35 * Math.abs(reach);
    return home.container() === props.container ? 48 * reach * Math.sin(Math.PI * span(home.settling.value(), start, start + 0.65)) : 0;
  };
  return <div class="ob-slot" style={position()} data-drop={target()} data-state={state()}>
    <Show when={present()} fallback={<Show when={home.editing()}>
      <button type="button" class="ob-gap" aria-label="Empty" tabindex={reachable() ? 0 : -1} data-slot={props.slot} onFocus={() => props.host.setCursor(place())} onClick={() => props.host.activate(place())} />
    </Show>}>
      <button type="button" class="ob-bubble" data-item={item()!} data-slot={props.slot} tabindex={reachable() ? 0 : -1} aria-label={name()}
        onFocus={() => props.host.setCursor(place())} onClick={() => props.host.activate(place())}>
        <Drift slot={props.slot}><BubbleFace item={item()!} turn={turn() + home.drift.turn(props.slot)} at={SLOT_POSITIONS[props.slot]} /></Drift>
      </button>
      <span class="ob-label">{name()}</span>
      <Show when={game()?.suspended && !home.editing()}><span class="ob-mark ob-suspended"><Icon name="pause" /></span></Show>
      <Show when={game()?.missingKey}><span class="ob-mark"><Icon name="info" /></span></Show>
      <Show when={home.editing() && home.zoom.value() > 0.15}><button type="button" class="ob-more" tabindex={-1} aria-label={`Options for ${name()}`} data-still="" onClick={() => props.host.show({ kind: "menu", item: item()! })}><i /><i /><i /></button></Show>
    </Show>
  </div>;
}

function Slots(props: { container: string; page?: number; host: SlotHost }) {
  return <For each={SLOT_INDICES}>{slot => <Slot container={props.container} page={props.page ?? 0} slot={slot} host={props.host} />}</For>;
}

function Halo(props: { cursor: Place; hidden?: boolean }) {
  const home = useShell().home;
  const position = () => SLOT_POSITIONS[props.cursor.slot % SLOTS];
  return <span class="ob-halo" data-hidden={home.held()?.pointer || home.view() || props.hidden ? "" : undefined} style={{ transform: `translate(${position()[0] / 16}rem, ${position()[1] / 16}rem)` }}><Drift slot={props.cursor.slot % SLOTS}><i /></Drift></span>;
}

function PageView(props: { index: number; host: SlotHost }) {
  const { home, themes } = useShell();
  const page = () => home.pages[props.index];
  const theme = () => themes.page(props.index, page().overrideFor);
  const transform = () => `translateY(${((props.index - home.scroll.value()) * home.pitch() / 16 - home.zoom.value()).toFixed(3)}rem) scale(${home.scale().toFixed(4)})`;
  return <div class="ob-homepage" data-container={page().id} style={{ transform: transform(), "--ob-label-color": theme()?.color, "--ob-label-shadow": theme()?.shadow === false ? "none" : undefined }}>
    <Show when={home.editing()}>
      <div class="ob-frame" style={{ opacity: home.zoom.value().toFixed(2) }} />
      <button type="button" class="ob-frame-wallpaper" tabindex={-1} data-still="" aria-label="Background" onFocus={() => props.host.aside(true)} onBlur={() => props.host.aside(false)} onClick={() => props.host.show({ kind: "wallpaper", page: props.index })}><svg viewBox="0 0 68 48" aria-hidden="true"><rect x="2" y="2" width="64" height="44" rx="6" fill="#ffffff" fill-opacity="0.12" stroke="#ffffff" stroke-width="4" /><path d="M4 32 C20 36 30 27 42 22 S58 17 64 19 V44 H4Z" fill="#ffffff" /></svg></button>
      <button type="button" class="ob-frame-add" tabindex={-1} data-still="" aria-label="Add page" onClick={() => home.addPage(props.index + 1)}><svg viewBox="0 0 76 52" aria-hidden="true"><path d="M2 26 L27 15 A25 25 0 1 1 27 37 Z" fill="#e2e8f6" /><path d="M46 14 h8 v8 h8 v8 h-8 v8 h-8 v-8 h-8 v-8 h8Z" fill="#1c2c6c" /></svg></button>
    </Show>
    <Slots container={page().id} host={props.host} />
    <Show when={page().id === props.host.cursor().container && page().id === home.container()}><Halo cursor={props.host.cursor()} hidden={props.host.beside()} /></Show>
  </div>;
}

function Wallpapers() {
  const { home, themes } = useShell();
  const layers = createMemo(() => {
    const low = Math.max(0, Math.floor(home.scroll.value())), high = Math.min(home.pages.length - 1, Math.ceil(home.scroll.value()));
    return [...new Set([low, high].map(index => themes.page(index, home.pages[index]?.overrideFor)?.image ?? home.pages[index]?.wallpaper))];
  }, { equals: (a, b) => a.length === b.length && a.every((item, index) => item === b[index]) });
  const opacity = (index: number) => index ? home.scroll.value() - Math.floor(home.scroll.value()) : 1;
  return <div class="ob-layers"><For each={layers()}>{(item, index) => {
    const picture = item?.startsWith("theme-data:///") ? item : PagePicture.is(item) ? PagePicture.url(item) : undefined;
    return <div class="ob-layer" style={{ opacity: opacity(index()).toFixed(3), "z-index": index() }}>
      <Show when={picture} fallback={<WaveWallpaper wallpaper={wallpaper(item)} />}>{src => <img class="ob-wallpaper" src={src()} alt="" />}</Show>
    </div>;
  }}</For></div>;
}

function Dots() {
  const { home, themes } = useShell();
  const dot = (index: number) => index === home.page() ? themes.active()?.currentDot : themes.active()?.dot;
  const shown = createMemo(() => {
    const first = Math.max(0, Math.min(home.pageCount() - DOTS, home.page() - (DOTS >> 1)));
    return Array.from({ length: Math.min(DOTS, home.pageCount()) }, (_, index) => first + index);
  });
  return <Show when={home.pageCount() > 1}><nav class="ob-dots" aria-label={home.folder() ? "Folder pages" : "Pages"}><For each={shown()}>{index =>
    <button type="button" tabindex={-1} aria-current={index === home.page() ? "page" : undefined} aria-label={`Page ${index + 1}`} onClick={() => home.go(index)}
      data-themed={dot(index) ? "" : undefined} style={{ background: dot(index) ? `url("${dot(index)}") center / contain no-repeat` : undefined }} />}</For></nav></Show>;
}

function FolderView(props: { folder: string; host: SlotHost }) {
  const home = useShell().home, sounds = useSounds();
  const grown = home.unfold.value, closed = home.scale() * FOLDER.bubble / FOLDER.radius;
  const transform = () => `translate(${home.origin().map(value => `${(value * (1 - grown()) / 16).toFixed(3)}rem`).join(", ")}) scale(${(closed + (1 - closed) * grown()).toFixed(4)})`;
  const apps = props.folder === APPLICATIONS;
  const count = () => home.layout.slots(props.folder).length;
  const visible = createMemo(() => {
    const at = home.folderScroll.value();
    const pages = new Set([Math.floor(at), Math.ceil(at), home.folderPage()]);
    return [...pages].filter(page => page >= 0 && page * SLOTS < count());
  }, { equals: (a, b) => a.length === b.length && a.every((item, index) => item === b[index]) });
  const pageStyle = (page: number) => {
    const offset = page - home.folderScroll.value();
    return {
      transform: `translateY(${(offset * FOLDER.pitch / 16).toFixed(3)}rem) scale(${FOLDER_SCALE})`,
      opacity: (1 - span(Math.abs(offset), 0, 1)).toFixed(3),
    };
  };
  return <div class="ob-folder" style={{ opacity: grown().toFixed(3) }} onClick={event => { if (event.target === event.currentTarget) { sounds.play("cancel"); home.enter(null); } }}>
    <div class="ob-folder-body" style={{ transform: transform() }}>
      <div class="ob-folder-ring" />
      <button type="button" class="ob-folder-name" disabled={apps} tabindex={-1} data-still="" onClick={() => props.host.show({ kind: "rename", folder: props.folder })}>{home.layout.folderName(props.folder)}</button>
      <div class="ob-folder-window" style={{ height: `${FOLDER.pitch / 16}rem` }}>
        <Show when={apps && !count()}><span class="ob-folder-empty">No applications found.</span></Show>
        <For each={visible()}>{page =>
          <div class="ob-homepage ob-folder-page" data-container={page === home.folderPage() ? props.folder : undefined} style={pageStyle(page)}>
            <Slots container={props.folder} page={page} host={props.host} />
            <Show when={props.host.cursor().container === props.folder && Math.floor(props.host.cursor().slot / SLOTS) === page}><Halo cursor={props.host.cursor()} /></Show>
          </div>
        }</For>
      </div>
    </div>
    <Show when={home.folder()}><Dots /></Show>
    <Show when={apps}><CornerButton onClick={() => home.enter(null)} /></Show>
  </div>;
}

function Carried() {
  const home = useShell().home;
  const transform = () => { const [x, y] = home.pointer[0](); return `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`; };
  return <Show when={home.held()?.pointer && home.held()}>{held => <div class="ob-carried" style={{ transform: transform() }}><BubbleFace item={held().item} clear /></div>}</Show>;
}

/** A bubble spinning twice as it grows from its slot to the middle of the screen, where its LiveArea opens behind it. */
function Opening() {
  const home = useShell().home;
  const progress = home.opening.value;
  const style = () => {
    const left = 1 - span(progress(), 0.15, 0.62), size = 2.3 - 1.3 * (1 - Math.min(1, progress() / 0.35)) ** 2;
    return { transform: `translate(${home.origin().map(value => `${(value * left / 16).toFixed(3)}rem`).join(", ")}) scale(${size.toFixed(3)})`, opacity: (1 - span(progress(), 0.8, 1)).toFixed(3) };
  };
  return <Show when={home.opened()} keyed>{path => <div class="ob-opening" style={style()}><BubbleFace item={path} turn={720 * (1 - (1 - progress()) ** 1.5)} /></div>}</Show>;
}

export function HomePage() {
  const shell = useShell(), home = shell.home;
  const navigation = useNavigation(), sounds = useSounds();
  let root!: HTMLElement;
  const [cursor, setCursor] = createSignal<Place>({ container: "", slot: 0 });
  const [dialog, setDialog] = createSignal<HomeDialog | null>(null);
  const container = () => root.querySelector<HTMLElement>(home.view() ? "[data-area][data-current]" : `[data-container='${home.container()}']`);
  const show = (next: HomeDialog) => setDialog(next);
  const showMenu = (item: string) => show({ kind: "menu", item });
  const close = () => setDialog(null);

  const launch = (path: string) => { sounds.play("open"); home.open(path); };
  const run = (item: string) => {
    const app = home.layout.application(item);
    if (app) { sounds.play("decide"); void window.Polymer.android?.launchIntent(app).catch(shell.fail); }
    else if (HomeLayout.isFolder(item)) { sounds.play("decide"); home.enter(item); }
    else if (item === "system:content") shell.navigate("/content");
    else if (item === "system:settings") shell.navigate("/settings");
    else launch(item);
  };
  const activate = (place: Place, onto = false) => {
    if (home.held()) { home.put(place, onto); return; }
    const item = home.layout.slots(place.container)[place.slot];
    if (item && (!home.editing() || HomeLayout.isFolder(item))) run(item);
    else if (item) show({ kind: "menu", item });
  };
  const [beside, setBeside] = createSignal(false);
  const host: SlotHost = { cursor, setCursor, activate: place => activate(place), show, aside: setBeside, beside };
  const localSlot = () => cursor().slot % SLOTS;
  const focusSlot = (slot: number) => {
    const slots = [...container()?.querySelectorAll<HTMLElement>("[data-slot]") ?? []];
    const distance = (element: HTMLElement) => { const [x, y] = SLOT_POSITIONS[Number(element.getAttribute("data-slot"))]; return Math.hypot(x - SLOT_POSITIONS[slot][0], (y - SLOT_POSITIONS[slot][1]) * 3); };
    slots.sort((a, b) => distance(a) - distance(b))[0]?.focus({ preventScroll: true });
  };
  const refocus = () => requestAnimationFrame(() => {
    if (!root.isConnected || navigation.overlayOpen()) return;
    const current = container();
    if (!current || current.contains(document.activeElement)) return;
    if (home.view()) (current.querySelector<HTMLElement>("[data-autofocus]"))?.focus();
    else focusSlot(localSlot());
  });
  const arrived = createMemo(() => Math.abs(home.camera.value() - home.view()) < 1);
  createEffect(() => [arrived(), home.held(), home.container(), home.page(), home.layout.slots(home.container()).length, home.view(), home.editing(), home.opened(), home.pages.length, navigation.hasOverlay(), shell.state.games.length], () => { refocus(); });

  const flip = (direction: number) => {
    const page = home.page() + direction;
    if (!home.go(page)) return;
    setCursor({ container: home.container(), slot: (home.folder() ? page * SLOTS : 0) + nearestIn(ROWS[direction > 0 ? 0 : 2], localSlot())! });
    refocus();
  };
  const step = (current: HTMLElement, direction: Direction) => {
    const slots = [...current.querySelectorAll<HTMLElement>("[data-slot]")];
    const next = neighbor(localSlot(), direction, slots.map(element => Number(element.getAttribute("data-slot"))));
    slots.find(element => Number(element.getAttribute("data-slot")) === next)?.focus({ preventScroll: true });
    if (next !== undefined || direction !== "right" || !ROWS[2].includes(localSlot()) || home.held()) return next !== undefined;
    const background = current.querySelector<HTMLElement>(".ob-frame-wallpaper");
    background?.focus();
    return !!background;
  };
  const move = (direction: InputAction["direction"]) => {
    const current = container();
    if (!current || !direction) return;
    if (beside() && direction !== "down") return void (direction === "right" || focusSlot(localSlot()));
    if (home.view() ? navigation.move(current, direction) : step(current, direction)) return;
    if (direction === "left" || direction === "right") { if (!home.folder()) home.look(home.view() + (direction === "left" ? -1 : 1)); }
    else if (!home.view()) flip(direction === "up" ? -1 : 1);
  };
  const back = () => {
    if (home.held()) home.release();
    else if (home.view()) home.look(0);
    else if (home.folder()) home.enter(null);
    else if (home.editing()) home.edit(false);
    else return false;
    return true;
  };
  const peel = () => { sounds.play("close"); home.close(path => shell.forget(path)); };
  const backButton = (action: InputAction) => {
    const path = home.area();
    if (!path || action.origin !== "controller") return back();
    const player = window.Polymer.controllers.players.find(player => player.controller?.id === action.sourceId);
    if (!player) return back();
    sounds.played = true;
    home.peel.hold(player.index, () => home.area() === path && navigation.navigationRoot === root && !shell.state.splash,
      () => { sounds.play("cancel"); back(); }, peel);
    return true;
  };
  onCleanup(() => home.peel.cancelHold());
  const details = () => {
    const item = home.layout.slots(cursor().container)[cursor().slot];
    if (home.view()) peel();
    else if (home.held()) activate(cursor(), true);
    else if (!home.editing()) show({ kind: "search" });
    else if (item) home.carry(item);
  };
  const option = () => {
    const item = home.layout.slots(cursor().container)[cursor().slot];
    if (home.view()) return false;
    if (home.folder() === APPLICATIONS) {
      if (item) showMenu(item);
      return true;
    }
    if (!home.editing()) home.edit(true);
    else if (item && !home.held()) showMenu(item);
    else if (!home.folder()) show({ kind: "wallpaper", page: home.page() });
    return true;
  };
  const turn = (direction: number) => { if (home.editing() || home.folder()) flip(direction); else home.look(home.view() + direction); };
  useInputScope(() => ({ root, navigation: true, handle: action => {
    if (shell.state.splash || home.opened() || home.peeled()) return true;
    if (action.type !== "back") home.peel.cancelHold();
    if ((action.type === "move" || action.type === "activate") && !container()?.contains(document.activeElement)) { refocus(); return true; }
    switch (action.type) {
      case "move": move(action.direction); return true;
      case "activate": if (home.view() || beside()) return false; activate(cursor()); return true;
      case "back": return backButton(action);
      case "details": details(); return true;
      case "option": return option();
      case "previous": turn(-1); return true;
      case "next": turn(1); return true;
      default: return false;
    }
  } }));

  createEffect(home.folder, (folder, left) => { const place = !folder && left && home.layout.find(left); if (place) setCursor(place); }, { defer: true });
  createEffect(home.editing, editing => sounds.play(editing ? "edit" : "settle"), { defer: true });
  createEffect(() => [home.page(), home.view()], () => { if (untrack(() => !home.opened() && !home.peeled())) sounds.play("page"); }, { defer: true });

  let wheeled = 0;
  const wheel = (event: WheelEvent) => {
    const now = performance.now();
    if (home.view() || home.held() || Math.abs(event.deltaY) < 4 || now - wheeled < 260) return;
    wheeled = now;
    home.go(home.page() + Math.sign(event.deltaY));
  };
  const visible = createMemo(() => {
    const at = home.scroll.value(), reach = Math.max(1.7, home.height() / home.pitch() / 2 + 1);
    return home.pages.map((_, index) => index).filter(index => Math.abs(index - at) < reach).join();
  });
  const pages = createMemo(() => visible() ? visible().split(",").map(Number) : []);
  const strip = () => `translateX(${(-100 * home.camera.value()).toFixed(3)}%)`;
  onSettled(() => root.addEventListener("click", home.click, true));
  onCleanup(() => queueMicrotask(() => home.release()));

  return <main ref={root} class="ob-home" data-editing={home.editing() ? "" : undefined} onPointerDown={event => home.down(event, showMenu)} onPointerMove={home.move} onPointerUp={home.up} onPointerCancel={home.cancel}
    onWheel={wheel}>
    <Wallpapers />
    <Show when={home.camera.value() < 1}><div class="ob-pages" style={{ transform: strip(), opacity: (1 - home.unfold.value()).toFixed(3) }}>
      <For each={pages()}>{index => <Show when={home.pages[index]}><PageView index={index} host={host} /></Show>}</For>
      <Show when={!home.unfolded()}><Dots /></Show>
      <Show when={!shell.state.total && !window.Polymer.android && home.layout.state.ready}><div class="ob-empty"><p>Add a library folder in Settings to fill the home screen.</p><ActionButton icon="settings" label="Settings" onClick={() => shell.navigate("/settings")} /></div></Show>
    </div></Show>
    <For each={home.areas()}>{(path, index) => <LiveArea path={path} index={index()} onClose={peel} />}</For>
    <Opening />
    <Show when={home.unfolded()} keyed>{folder => <FolderView folder={folder} host={host} />}</Show>
    <Show when={!home.editing() && !home.folder()}>
      <Show when={home.view() > 0}><TurnButton side="left" label="Previous" onClick={() => home.look(home.view() - 1)} /></Show>
      <Show when={home.view() < home.areas().length}><TurnButton side="right" label="Next" onClick={() => home.look(home.view() + 1)} /></Show>
    </Show>
    <Show when={home.editing() && home.zoom.value() > 0.3 && !dialog()}><div class="ob-editbar" data-still="">
      <CornerButton onClick={() => back()} />
      <Show when={home.held() && !home.held()!.pointer} fallback={<>
        <ActionButton action="back" label="Back" onClick={() => home.edit(false)} />
        <ActionButton action="option" label="Menu" onClick={() => option()} />
        <ActionButton action="details" label="Move mode" onClick={details} />
      </>}>
        <ActionButton action="activate" label="Place" onClick={() => activate(cursor())} />
        <ActionButton action="details" label="Put in folder" onClick={details} />
        <ActionButton action="back" label="Cancel" onClick={() => home.release()} />
      </Show>
    </div></Show>
    <Carried />
    <Show when={!home.editing() && !home.folder() && !home.view() && !dialog()}><SearchButton onClick={() => show({ kind: "search" })} /></Show>
    <Show when={dialog()} keyed>{current => <>
      <Show when={current.kind === "search"}><SearchPage onClose={close} onOpen={path => { close(); home.look(0); launch(path); }} /></Show>
      <Show when={current.kind === "wallpaper" && current}>{item => <WallpaperDialog page={item().page} onClose={close} />}</Show>
      <Show when={current.kind === "menu" && current}>{item => <BubbleMenu item={item().item} onClose={close} onOpen={run} onRename={folder => show({ kind: "rename", folder })} />}</Show>
      <Show when={current.kind === "rename" && current}>{item => <FolderName folder={item().folder} onClose={close} />}</Show>
    </>}</Show>
  </main>;
}

