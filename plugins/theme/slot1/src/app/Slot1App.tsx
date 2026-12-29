import { For, Show, createTrackedEffect, createEffect, createMemo, createSignal, onSettled, untrack, type ParentProps } from "solid-js";
import { createRouter, memoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { android, windowCaption } from "@polymer-fe/frontend/platform";
import { NavigationProvider, useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { Slot1Navigation, useSounds } from "../ui/sounds";
import { ActionButton, Dialog } from "../ui/controls";
import { TextInputPrompt } from "../pages/game/Keyboard";
import { CarouselPage } from "../pages/CarouselPage";
import { InspectPage } from "../pages/InspectPage";
import { SettingsPage } from "../pages/SettingsPage";
import { GamePage } from "../pages/game/GamePage";
import { CartStage } from "../ui/cart";
import { Appearance } from "../ui/appearance";
import { FONTS, ShellProvider, WIPE_MS, useShell } from "./shell";

const history = memoryHistory("/");
const TOAST_MS = 4000;
const CAPTION = 32, EDGE = windowCaption ? 4 : 0, REACH = 48, REVEAL_MS = 150;
const CAPTION_GLYPHS = ["M5 12h14", "M6 6h12v12H6z", "M6 6l12 12M18 6L6 18"];

function CaptionButtons(props: { reveal: number }) {
  return <div class="sk-caption-buttons" style={{ opacity: props.reveal.toFixed(2) }} aria-hidden="true">
    <For each={CAPTION_GLYPHS}>{glyph => <span><svg viewBox="0 0 24 24"><path d={glyph} fill="none" stroke="#ffffff" stroke-width="1.5" /></svg></span>}</For>
  </div>;
}

function ProgressBar(props: { label: string; percent: number | null }) {
  return <div class="sk-progress" role="progressbar" aria-label={props.label} aria-valuenow={props.percent ?? undefined} data-indeterminate={props.percent === null || undefined}>
    <span style={{ width: props.percent === null ? undefined : `${props.percent}%` }} />
  </div>;
}

function Toasts() {
  const shell = useShell();
  const scraping = createMemo(() => shell.state.games.filter(game => game.scraping));
  const scrapePercent = () => {
    const total = scraping().reduce((sum, game) => sum + game.scraping!.total, 0);
    const completed = scraping().reduce((sum, game) => sum + game.scraping!.completed, 0);
    return total ? Math.round(completed * 100 / total) : null;
  };
  const visible = createMemo(() => Object.values(shell.state.notifications).filter(item => !item.dismissed).slice(-3));
  createTrackedEffect(() => {
    const settled = visible().filter(item => item.state !== "running");
    if (!settled.length) return;
    const timer = setTimeout(() => settled.forEach(item => shell.notifications.dismiss(item.id)), TOAST_MS);
    return () => clearTimeout(timer);
  });
  return <div class="sk-toasts">
    <Show when={scraping().length}>
      <div class="sk-toast" data-state="running">
        <span>Scraping game library</span>
        <strong>{scraping().length === 1 ? scraping()[0].name : `${scraping().length} games`}</strong>
        <ProgressBar label="Scraping game library" percent={scrapePercent()} />
      </div>
    </Show>
    <For each={visible()}>{item =>
    <div class="sk-toast" data-state={item.state}>
      <Show when={item.icon}>{icon => <img src={icon()} alt="" />}</Show>
      <span>{item.title}</span><strong>{item.message}</strong>
      <Show when={item.state === "running"}>
        <ProgressBar label={item.title} percent={item.total && item.total > 0 && item.completed != null
          ? Math.min(100, Math.max(0, Math.round(100 * item.completed / item.total))) : null} />
      </Show>
    </div>
  }</For></div>;
}

function DownloadStatus() {
  const shell = useShell();
  let root!: HTMLDivElement;
  useInputScope(() => ({ root, overlay: true, handle: () => true }));
  return <div ref={root} class="sk-download">
    <Show when={shell.download()}>{progress =>
      <div class="sk-download-panel">
        <div>{progress().label}<Show when={progress().percent !== null}><span>{progress().percent}%</span></Show></div>
        <ProgressBar label={progress().label} percent={progress().percent} />
      </div>
    }</Show>
  </div>;
}

function Iris() {
  const shell = useShell();
  useInputScope(() => ({ root: document.body, enabled: shell.state.cover, overlay: true, handle: () => true }));
  const [progress, setProgress] = createSignal(0);
  createTrackedEffect(() => {
    const target = shell.state.cover ? 1 : 0, from = untrack(progress), start = performance.now();
    if (from === target) return;
    let frame = requestAnimationFrame(function wipe(now) {
      const t = Math.min(1, (now - start) / WIPE_MS);
      setProgress(from + (target - from) * CartStage.ease(t));
      if (t < 1) frame = requestAnimationFrame(wipe);
    });
    return () => cancelAnimationFrame(frame);
  });
  const loading = () => {
    const phase = shell.state.phase;
    if (phase.kind === "idle" || progress() !== 1) return undefined;
    if (phase.kind === "preparing") return `Launching ${phase.name}…`;
    const name = shell.state.games.find(game => game.path === shell.state.draft?.path)?.name ?? phase.name;
    if (phase.kind === "launching") return `Launching ${name}…`;
    return `${phase.resumable ? "Suspending" : "Closing"} ${name}`;
  };
  const radius = () => 150 * (1 - progress());
  return <Show when={progress() > 0}>
    <div class="sk-iris" style={{ "background-image": `radial-gradient(circle at 50% 100%, rgba(0, 0, 0, 0) ${radius().toFixed(2)}vh, #000000 ${(radius() + 0.5).toFixed(2)}vh)` }}>
      <Show when={loading()}>{label => <p class="sk-iris-label">{label()}</p>}</Show>
    </div>
  </Show>;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const playing = () => location.pathname === "/game";
  const sounds = useSounds();
  createEffect(() => location.pathname, path => { if (path === "/inspect" || path === "/settings") sounds.play("open"); }, { defer: true });
  useInputScope(() => ({ root: document.body, handle: action => {
    if (action.type !== "pause" && action.type !== "confirm" || playing()) return false;
    shell.navigate(location.pathname === "/settings" ? "/" : "/settings");
    return true;
  } }));
  createTrackedEffect(() => {
    const mode = shell.state.mode, appearance = new Appearance(shell.state.appearance, mode);
    const root = document.documentElement, platform = shell.state.platform;
    const game = platform ? shell.state.games[shell.state.selected[platform] ?? 0] : undefined;
    const style = appearance.style({ platform, blurhash: game?.artworkBlurhash });
    root.setAttribute("data-color-mode", mode);
    root.toggleAttribute("data-scrolling", shell.state.appearance.speed > 0);
    root.style.setProperty("--sk-font", `"${shell.state.font}"`);
    for (const name of Appearance.variables) {
      if (style[name]) root.style.setProperty(name, style[name]);
      else root.style.removeProperty(name);
    }
  });
  createTrackedEffect(() => {
    const tones = new Appearance(shell.state.appearance, shell.state.mode).chrome(), face = FONTS[shell.state.font];
    window.Polymer?.chrome.setStyle({
      scrim: "#00000040", surface: tones.surface, border: "#00000000", borderWidth: 0, divider: tones.divider, shadow: "#00000059",
      rounding: 16, padding: 10, width: 416,
      title: { font: face, size: 18, color: tones.title }, body: { font: face, size: 14, color: tones.body },
      align: "center", accent: tones.accent, selection: "#000000", selectionText: "#ffffff",
      button: { fill: "#6e6e6e8c", text: "#ffffff", stroke: "#00000000", focusFill: "#000000", focusText: "#ffffff" },
      primary: { fill: "#24d49a", text: "#ffffff", stroke: "#00000000", focusFill: "#000000", focusText: "#ffffff" },
      focusRing: "#00000000", buttonRounding: 9,
    }).catch(error => console.warn("slot1: chrome style", error));
  });
  const [inset, setInset] = createSignal(EDGE);
  const [height, setHeight] = createSignal(window.innerHeight - EDGE);
  let width = window.innerWidth;
  const measure = () => {
    const typing = android && width === window.innerWidth && window.innerHeight < height()
      && document.activeElement?.matches("input, textarea");
    width = window.innerWidth;
    if (!typing) setHeight(window.innerHeight - EDGE);
    document.documentElement.style.setProperty("--sk-height", typing ? `${height()}px` : "100vh");
    document.getElementById("root")!.style.height = typing ? `${height()}px` : "";
  };
  let frame = 0, revealed = false;
  const reveal = (show: boolean) => {
    if (show === revealed) return;
    revealed = show;
    cancelAnimationFrame(frame);
    const from = inset(), target = show ? CAPTION : EDGE, start = performance.now();
    frame = requestAnimationFrame(function slide(now) {
      const t = Math.min(1, (now - start) / REVEAL_MS);
      setInset(from + (target - from) * CartStage.ease(t));
      if (t < 1) frame = requestAnimationFrame(slide);
    });
  };
  const hover = (event: MouseEvent) => reveal(windowCaption && event.clientY < (revealed ? CAPTION : 0) + REACH);
  createTrackedEffect(() => {
    document.getElementById("root")!.style.paddingTop = `${inset().toFixed(1)}px`;
    shell.update(state => { state.unit = (height() - inset()) / 100; });
  });
  onSettled(() => {
    window.addEventListener("resize", measure);
    window.addEventListener("mousemove", hover);
    return () => { window.removeEventListener("resize", measure); window.removeEventListener("mousemove", hover); cancelAnimationFrame(frame); };
  });
  return <><Show when={windowCaption}><CaptionButtons reveal={(inset() - EDGE) / (CAPTION - EDGE)} /></Show><div class="sk-screen" data-playing={playing() || undefined} data-inserting={shell.state.inserting ? "" : undefined}>
    {props.children}
    <Iris />
    <Show when={shell.download()}><DownloadStatus /></Show>
    <TextInputPrompt source={useNavigation().fields} />
    <Show when={shell.launchConfirmation()}>{prompt => <Dialog open title={prompt().title} onClose={() => prompt().answer(false)} buttons={<>
      <ActionButton action="back" tone="gray" label="Cancel" focusable data-autofocus onClick={() => prompt().answer(false)} />
      <ActionButton tone="red" label={prompt().confirm} focusable onClick={() => prompt().answer(true)} />
    </>}><p>{prompt().description}</p></Dialog>}</Show>
    <Toasts />
  </div></>;
}

function Root(props: ParentProps) {
  const navigation = new Slot1Navigation();
  const source = new InputActionSource(window.Polymer, navigation);
  onSettled(() => { source.start(); return () => source.dispose(); });
  return <NavigationProvider controller={navigation}><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
}

const Router = createRouter({
  history,
  routes: [
    { path: "/", component: CarouselPage },
    { path: "/inspect", component: InspectPage },
    { path: "/settings", component: SettingsPage },
    { path: "/game", component: GamePage },
  ],
});

export function Slot1App() {
  return <Router>{Root}</Router>;
}
