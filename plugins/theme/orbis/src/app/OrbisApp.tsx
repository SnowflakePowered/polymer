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
import { FONTS, Font } from "./font";
import { ShellProvider, useShell } from "./shell";

const history = createMemoryHistory();
const SLIDE_MS = 200;
const REACH = 64;
const CHROME_SETTLE_MS = 200;
const GLOSSY = { fill: "#00000000", text: "#ffffff", stroke: "#ffffff29", focusFill: "#00000000", focusText: "#ffffff", gloss: "#ffffff80", glow: "#ffffffd9", strong: true };
const CAPTION_GLYPHS = ["M5 12h14", "M6 6h12v12H6z", "M6 6l12 12M18 6L6 18"];

function CaptionButtons() {
  return <div class="ob-caption-buttons" aria-hidden="true">
    <For each={CAPTION_GLYPHS}>{glyph => <span><svg viewBox="0 0 24 24"><path d={glyph} fill="none" stroke="#ffffff" stroke-width="1.5" /></svg></span>}</For>
  </div>;
}

function Toasts() {
  const shell = useShell();
  const latest = createMemo(() => {
    const items = Object.values(shell.state.notifications);
    return items.filter(item => !item.dismissed).at(-1) ?? items.filter(item =>
      item.state === "running" && (item.kind === "download" || item.kind === "extract" || item.kind === "update")
    ).at(-1);
  });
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
  createEffect(() => {
    const rem = shell.home.unit() * 16;
    const font = FONTS.find(item => item.value === Font.current())!;
    const url = (path: string) => new URL(path, window.location.href).href;
    const timer = setTimeout(() => window.Polymer?.chrome.setStyle({
      scrim: "#0000008c", surface: "#26282e", footer: "#26282e", border: "#ffffff47", borderWidth: 1, divider: "#ffffff47", shadow: "#000000a6",
      rounding: rem * 0.8, padding: rem * 1.1, width: rem * 41,
      title: { font: url(font.bold), size: rem * 1.4, color: "#ffffff" }, body: { font: url(font.regular), size: rem * 1.15, color: "#d2d4d8" },
      align: "center", titleUnderline: true, accent: "#ffffff", selection: "#00000000", selectionText: "#ffffff",
      button: GLOSSY, primary: GLOSSY,
      focusRing: "#00000000", buttonRounding: rem * 0.75, buttonOrder: "cancel-first",
      choice: { rounding: 0, marker: false, badge: "#ffffff24", hover: "#ffffff14", glow: "#ffffff8c", height: 4 },
    }).catch(error => console.warn("orbis: chrome style", error)), CHROME_SETTLE_MS);
    onCleanup(() => clearTimeout(timer));
  });
  const hover = (event: MouseEvent) => setCaptioned(!ANDROID && event.clientY < REACH);
  onMount(() => {
    void Font.restore();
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
