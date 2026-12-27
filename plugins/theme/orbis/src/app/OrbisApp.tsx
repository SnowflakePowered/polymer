import { For, Show, createTrackedEffect, createEffect, createMemo, createSignal, onSettled, type ParentProps } from "solid-js";
import { createRouter, memoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { NavigationProvider, useInputScope, useNavigation } from "@polymer-fe/solid/navigation";
import { OrbisNavigation, useSounds } from "../ui/sounds";
import { NoticeView, Notifications, StatusBar } from "../ui/status";
import { DownloadDialog, Splash } from "../ui/splash";
import { ActionButton, Dialog } from "../ui/controls";
import { TextInputPrompt } from "../pages/game/Keyboard";
import { HomePage } from "../pages/HomePage";
import { SettingsPage } from "../pages/SettingsPage";
import { GamePage } from "../pages/game/GamePage";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { ANDROID } from "./platform";
import { FONTS, Font } from "./font";
import { ShellProvider, useShell } from "./shell";

const history = memoryHistory("/");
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
    return items.filter(item => !item.dismissed).at(-1);
  });
  const [shown, setShown] = createSignal<Notification>();
  createTrackedEffect(() => {
    const item = latest();
    if (item) { setShown(() => item); return; }
    const timer = setTimeout(() => setShown(undefined), SLIDE_MS);
    return () => clearTimeout(timer);
  });
  return <Show when={shown()} keyed>{item => <div class="ob-toast" data-leaving={latest() ? undefined : ""}><NoticeView item={item} onDismiss={() => shell.dismissNotice(item.id)} /></div>}</Show>;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const playing = () => location.pathname === "/game";
  const settings = () => location.pathname === "/settings";
  const sounds = useSounds();
  const [captioned, setCaptioned] = createSignal(false);
  createEffect(() => location.pathname, path => { if (path === "/settings") sounds.play("open"); }, { defer: true });
  useInputScope(() => ({ root: document.body, handle: action => {
    if (action.type !== "pause" && action.type !== "confirm" || playing() || shell.state.splash) return false;
    shell.navigate(settings() ? "/" : "/settings");
    return true;
  } }));
  createTrackedEffect(() => { document.documentElement.style.fontSize = `${(shell.home.unit() * 16).toFixed(3)}px`; });
  createTrackedEffect(() => {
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
    return () => clearTimeout(timer);
  });
  const hover = (event: MouseEvent) => setCaptioned(!ANDROID && event.clientY < REACH);
  onSettled(() => {
    void Font.restore();
    window.addEventListener("mousemove", hover);
    return () => window.removeEventListener("mousemove", hover);
  });
  return <div class="ob-screen" data-editing={shell.home.editing() && !playing() && !settings() ? "" : undefined}>
    {props.children}
    <Show when={!playing()}>
      <StatusBar captioned={captioned()} onNavigate={() => { if (settings()) shell.navigate("/", true); }} />
      <Show when={!captioned() && !shell.state.covered}><Notifications /></Show>
    </Show>
    <Splash />
    <DownloadDialog />
    <TextInputPrompt source={useNavigation().fields} />
    <Show when={shell.launchConfirmation()}>{prompt => <Dialog open title={prompt().title} onClose={() => prompt().answer(false)} buttons={<>
      <ActionButton action="back" tone="gray" label="Cancel" focusable data-autofocus onClick={() => prompt().answer(false)} />
      <ActionButton tone="red" label={prompt().confirm} focusable onClick={() => prompt().answer(true)} />
    </>}><p>{prompt().description}</p></Dialog>}</Show>
    <Toasts />
    <Show when={captioned()}><CaptionButtons /></Show>
  </div>;
}

function Root(props: ParentProps) {
  const navigation = new OrbisNavigation();
  const source = new InputActionSource(window.Polymer, navigation);
  onSettled(() => { source.start(); return () => source.dispose(); });
  return <NavigationProvider controller={navigation}><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
}

const Router = createRouter({
  history,
  routes: [
    { path: "/", component: HomePage },
    { path: "/settings", component: SettingsPage },
    { path: "/game", component: GamePage },
  ],
});

export function OrbisApp() {
  return <Router>{Root}</Router>;
}
