import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, type ParentProps } from "solid-js";
import { MemoryRouter, Route, createMemoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { NavigationProvider, useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { OrbisNavigation, useSounds } from "../ui/sounds";
import { Notifications, StatusBar } from "../ui/status";
import { Progress } from "../ui/controls";
import { Splash } from "../ui/splash";
import { TextInputPrompt } from "../pages/game/Keyboard";
import { HomePage } from "../pages/HomePage";
import { SettingsPage } from "../pages/SettingsPage";
import { GamePage } from "../pages/game/GamePage";
import { ANDROID } from "./platform";
import { ShellProvider, useShell } from "./shell";

const history = createMemoryHistory();
const TOAST_MS = 4000;
const REACH = 64;
const FONT = new URL("/fonts/Roboto.ttf", location.href).href;
const CAPTION_GLYPHS = ["M5 12h14", "M6 6h12v12H6z", "M6 6l12 12M18 6L6 18"];

function CaptionButtons() {
  return <div class="ob-caption-buttons" aria-hidden="true">
    <For each={CAPTION_GLYPHS}>{glyph => <span><svg viewBox="0 0 24 24"><path d={glyph} fill="none" stroke="#ffffff" stroke-width="1.5" /></svg></span>}</For>
  </div>;
}

function Toasts() {
  const shell = useShell();
  const visible = createMemo(() => Object.values(shell.state.notifications).filter(item => !item.dismissed).slice(-3));
  createEffect(() => {
    const settled = visible().filter(item => item.state !== "running");
    if (!settled.length) return;
    const timer = setTimeout(() => settled.forEach(item => shell.notifications.dismiss(item.id)), TOAST_MS);
    onCleanup(() => clearTimeout(timer));
  });
  return <div class="ob-toasts"><For each={visible()}>{item =>
    <div class="ob-toast" data-state={item.state}><strong>{item.title}</strong><span>{item.message}</span><Show when={item.state === "running" && item.total}><Progress value={(item.completed ?? 0) / item.total!} /></Show></div>
  }</For></div>;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const playing = () => location.pathname === "/game";
  const settings = () => location.pathname === "/settings";
  const sounds = useSounds();
  const [captioned, setCaptioned] = createSignal(false);
  createEffect(on(() => location.pathname, path => { if (path === "/settings") sounds.play("open"); }, { defer: true }));
  useInputScope(() => ({ root: document.body, handle: action => {
    if (action.type !== "pause" && action.type !== "confirm" || playing() || shell.state.splash) return false;
    shell.navigate(settings() ? "/" : "/settings");
    return true;
  } }));
  createEffect(() => { document.documentElement.style.fontSize = `${(shell.home.unit() * 16).toFixed(3)}px`; });
  const hover = (event: MouseEvent) => setCaptioned(!ANDROID && event.clientY < REACH);
  onMount(() => {
    window.Polymer?.chrome.setStyle({
      scrim: "#00081c8c", surface: "#12305ff2", border: "#8fd0ff66", borderWidth: 1, divider: "#ffffff33", shadow: "#00000080",
      rounding: 10, padding: 18, width: 440,
      title: { font: FONT, size: 20, color: "#ffffff" }, body: { font: FONT, size: 15, color: "#d3e4f7" },
      align: "center", accent: "#29c5ff", selection: "#29c5ff", selectionText: "#04203a",
      button: { fill: "#ffffff29", text: "#ffffff", stroke: "#ffffff59", focusFill: "#29b9f5", focusText: "#ffffff" },
      primary: { fill: "#ffffff29", text: "#ffffff", stroke: "#ffffff59", focusFill: "#29b9f5", focusText: "#ffffff" },
      focusRing: "#8ff0ff", buttonRounding: 6,
    }).catch(error => console.warn("orbis: chrome style", error));
    window.addEventListener("mousemove", hover);
    onCleanup(() => window.removeEventListener("mousemove", hover));
  });
  return <div class="ob-screen">
    {props.children}
    <Show when={!playing()}>
      <StatusBar captioned={captioned()} onNavigate={() => { if (settings()) shell.navigate("/", true); }} />
      <Show when={!captioned()}><Notifications /></Show>
    </Show>
    <Splash />
    <TextInputPrompt source={useNavigation().fields} />
    <Toasts />
    <Show when={captioned()}><CaptionButtons /></Show>
  </div>;
}

function Root(props: ParentProps) {
  const navigation = new OrbisNavigation();
  const source = new InputActionSource(window.Polymer, navigation);
  onMount(() => { source.start(); onCleanup(() => source.dispose()); });
  return <NavigationProvider controller={navigation}><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
}

export function OrbisApp() {
  return <MemoryRouter history={history} root={Root}>
    <Route path="/" component={HomePage} />
    <Route path="/settings" component={SettingsPage} />
    <Route path="/game" component={GamePage} />
  </MemoryRouter>;
}
