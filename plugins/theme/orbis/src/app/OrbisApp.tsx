import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, type ParentProps } from "solid-js";
import { MemoryRouter, Route, createMemoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { NavigationProvider, useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { OrbisNavigation, useSounds } from "../ui/sounds";
import { NoticeView, Notifications, StatusBar } from "../ui/status";
import { Splash } from "../ui/splash";
import { TextInputPrompt } from "../pages/game/Keyboard";
import { HomePage } from "../pages/HomePage";
import { SettingsPage } from "../pages/SettingsPage";
import { GamePage } from "../pages/game/GamePage";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { ANDROID } from "./platform";
import { Font } from "./font";
import { ShellProvider, useShell } from "./shell";

const history = createMemoryHistory();
const SLIDE_MS = 200;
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
  const latest = createMemo(() => Object.values(shell.state.notifications).filter(item => !item.dismissed).at(-1));
  const [shown, setShown] = createSignal<Notification>();
  createEffect(() => {
    const item = latest();
    if (item) return setShown(() => item);
    const timer = setTimeout(() => setShown(undefined), SLIDE_MS);
    onCleanup(() => clearTimeout(timer));
  });
  return <Show when={shown()} keyed>{item => <div class="ob-toast" data-leaving={latest() ? undefined : ""}><NoticeView item={item} /></div>}</Show>;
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
    void Font.restore();
    window.Polymer?.chrome.setStyle({
      scrim: "#0000008c", surface: "#26282e", footer: "#26282e", border: "#ffffff47", borderWidth: 1, divider: "#ffffff47", shadow: "#000000a6",
      rounding: 13, padding: 18, width: 600,
      title: { font: FONT, size: 22, color: "#ffffff" }, body: { font: FONT, size: 17, color: "#d2d4d8" },
      align: "center", titleUnderline: true, accent: "#ffffff", selection: "#ffffff38", selectionText: "#ffffff",
      button: { fill: "#ffffff24", text: "#ffffff", stroke: "#ffffff29", focusFill: "#ffffff52", focusText: "#ffffff" },
      primary: { fill: "#ffffff24", text: "#ffffff", stroke: "#ffffff29", focusFill: "#ffffff52", focusText: "#ffffff" },
      focusRing: "#ffffffd9", buttonRounding: 12, buttonOrder: "cancel-first",
      choice: { rounding: 0, marker: false, badge: "#ffffff24", hover: "#ffffff14" },
    }).catch(error => console.warn("orbis: chrome style", error));
    window.addEventListener("mousemove", hover);
    onCleanup(() => window.removeEventListener("mousemove", hover));
  });
  return <div class="ob-screen" data-editing={shell.home.editing() && !playing() && !settings() ? "" : undefined}>
    {props.children}
    <Show when={!playing()}>
      <StatusBar captioned={captioned()} onNavigate={() => { if (settings()) shell.navigate("/", true); }} />
      <Show when={!captioned() && !shell.state.covered}><Notifications /></Show>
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
