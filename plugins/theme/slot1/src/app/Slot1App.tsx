import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount, untrack, type ParentProps } from "solid-js";
import { MemoryRouter, Route, createMemoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { NavigationController, NavigationProvider, useInputScope } from "../ui/input";
import { CarouselPage } from "../pages/CarouselPage";
import { InspectPage } from "../pages/InspectPage";
import { SettingsPage } from "../pages/SettingsPage";
import { GamePage } from "../pages/game/GamePage";
import { CartStage } from "../ui/cart";
import { ShellProvider, WIPE_MS, useShell } from "./shell";

const history = createMemoryHistory();
const TOAST_MS = 4000;

function Toasts() {
  const shell = useShell();
  const visible = createMemo(() => Object.values(shell.state.notifications).filter(item => !item.dismissed).slice(-3));
  createEffect(() => {
    const settled = visible().filter(item => item.state !== "running");
    if (!settled.length) return;
    const timer = setTimeout(() => settled.forEach(item => shell.notifications.dismiss(item.id)), TOAST_MS);
    onCleanup(() => clearTimeout(timer));
  });
  return <div class="sk-toasts"><For each={visible()}>{item =>
    <div class="sk-toast" data-state={item.state}><span>{item.title}</span><strong>{item.message}</strong></div>
  }</For></div>;
}

function Iris() {
  const shell = useShell();
  const [progress, setProgress] = createSignal(0);
  createEffect(() => {
    const target = shell.state.cover ? 1 : 0, from = untrack(progress), start = performance.now();
    if (from === target) return;
    let frame = requestAnimationFrame(function wipe(now) {
      const t = Math.min(1, (now - start) / WIPE_MS);
      setProgress(from + (target - from) * CartStage.ease(t));
      if (t < 1) frame = requestAnimationFrame(wipe);
    });
    onCleanup(() => cancelAnimationFrame(frame));
  });
  const loading = () => {
    const phase = shell.state.phase;
    if (phase.kind !== "launching" || progress() !== 1) return undefined;
    return shell.state.games.find(game => game.path === shell.state.draft?.path)?.name ?? phase.name;
  };
  const radius = () => 150 * (1 - progress());
  return <Show when={progress() > 0}>
    <div class="sk-iris" style={{ "background-image": `radial-gradient(circle at 50% 100%, rgba(0, 0, 0, 0) ${radius().toFixed(2)}vh, #000000 ${(radius() + 0.5).toFixed(2)}vh)` }}>
      <Show when={loading()}>{name => <p class="sk-iris-label">Loading {name()}</p>}</Show>
    </div>
  </Show>;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const playing = () => location.pathname === "/game";
  useInputScope(() => ({ root: document.body, handle: action => {
    if (action.type !== "pause" || playing()) return false;
    shell.navigate(location.pathname === "/settings" ? "/" : "/settings");
    return true;
  } }));
  let screen!: HTMLDivElement;
  const measure = () => {
    const height = screen.getBoundingClientRect().height;
    if (height) shell.update("unit", height / 100);
    else requestAnimationFrame(measure);
  };
  onMount(() => {
    requestAnimationFrame(measure);
    window.addEventListener("resize", measure);
    onCleanup(() => window.removeEventListener("resize", measure));
  });
  return <div ref={screen} class="sk-screen" data-playing={playing() || undefined} data-inserting={shell.state.inserting ? "" : undefined}>
    {props.children}
    <Iris />
    <Toasts />
  </div>;
}

function Root(props: ParentProps) {
  const navigation = new NavigationController();
  const source = new InputActionSource(window.Polymer, navigation);
  onMount(() => { source.start(); onCleanup(() => source.dispose()); });
  return <NavigationProvider controller={navigation}><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
}

export function Slot1App() {
  return <MemoryRouter history={history} root={Root}>
    <Route path="/" component={CarouselPage} />
    <Route path="/inspect" component={InspectPage} />
    <Route path="/settings" component={SettingsPage} />
    <Route path="/game" component={GamePage} />
  </MemoryRouter>;
}
