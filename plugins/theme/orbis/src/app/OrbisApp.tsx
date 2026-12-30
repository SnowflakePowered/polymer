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
import { ContentManager } from "../pages/ContentManager";
import { SettingsPage } from "../pages/SettingsPage";
import { GamePage } from "../pages/game/GamePage";
import { QuickMenu } from "../pages/QuickMenu";
import { Motion, Presence } from "solid-motion";
import { ANDROID, focusTarget } from "./platform";
import { FONTS, Font } from "./font";
import { ShellProvider, useShell } from "./shell";

const history = memoryHistory("/");
const REACH = 64;
const CHROME_SETTLE_MS = 200;
const GLOSSY = { fill: "#00000000", text: "#ffffff", stroke: "#ffffff29", focusFill: "#00559488", focusText: "#ffffff", gloss: "#ffffff80", glow: "#00f6ffad", strong: true };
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
    const download = shell.download();
    return items.filter(item => !item.dismissed && (!download || item.pluginId !== download.id)).at(-1);
  });
  return <Presence><Show when={latest()} keyed>{item =>
    <Motion.div class="ob-toast" initial={{ transform: "translateX(27rem)" }} animate={{ transform: "translateX(0rem)" }} transition={{ duration: 0.2, ease: "easeOut" }}
      exit={{ transform: "translateX(27rem)", transition: { duration: 0.2, ease: "easeIn" } }}>
      <NoticeView item={item} onDismiss={() => shell.dismissNotice(item.id)} />
    </Motion.div>
  }</Show></Presence>;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const playing = () => location.pathname === "/game";
  const applet = () => location.pathname === "/settings" || location.pathname === "/content";
  const sounds = useSounds();
  const [focused, setFocused] = createSignal(true);
  let music!: HTMLAudioElement;
  createTrackedEffect(() => {
    const source = sounds.musicUrl(shell.themes.active()?.music);
    if (!source || !focused() || playing() || shell.state.splash || shell.state.launch) {
      music?.pause();
      return;
    }
    if (music.src !== source) music.src = source;
    void music.play().catch(error => console.warn("orbis: music", error));
  });
  const [captioned, setCaptioned] = createSignal(false);
  createEffect(applet, open => { if (open) sounds.play("open"); }, { defer: true });
  useInputScope(() => ({ root: document.body, handle: action => {
    if (action.type !== "confirm" || playing() || shell.state.splash) return false;
    shell.navigate(applet() ? "/" : "/settings");
    return true;
  } }));
  createTrackedEffect(() => { document.documentElement.style.fontSize = `${(shell.home.unit() * 16).toFixed(3)}px`; });
  createTrackedEffect(() => {
    const rem = shell.home.unit() * 16;
    const font = FONTS.find(item => item.value === Font.current())!;
    const url = (path: string) => new URL(path, window.location.href).href;
    const timer = setTimeout(() => window.Polymer?.chrome.setStyle({
      scrim: "#00000040", surface: "#25252a", footer: "#25252a", border: "#ffffff24", borderWidth: 1, divider: "#ffffff00", shadow: "#00000060",
      rounding: rem * .65, padding: rem * 2.5, width: rem * 47,
      title: { font: url(font.regular), size: rem * 1.875, color: "#ffffff" }, body: { font: url(font.regular), size: rem * 1.625, color: "#ffffff" },
      align: "start", titleUnderline: false, accent: "#00dcff", selection: "#00000000", selectionText: "#ffffff",
      button: GLOSSY, primary: GLOSSY,
      focusRing: "#00deff", buttonRounding: rem * .625, buttonOrder: "cancel-first",
      choice: { rounding: 0, marker: false, badge: "#ffffff24", hover: "#ffffff14", glow: "#ffffff8c", height: 4 },
    }).catch(error => console.warn("orbis: chrome style", error)), CHROME_SETTLE_MS);
    return () => clearTimeout(timer);
  });
  const hover = (event: MouseEvent) => setCaptioned(!ANDROID && event.clientY < REACH);
  onSettled(() => {
    void Font.restore();
    music.volume = .35;
    void sounds.restoreMusic().catch(error => console.warn("orbis: music", error));
    const focus = () => setFocused(true);
    const blur = () => setFocused(false);
    focusTarget.addEventListener("focus", focus);
    focusTarget.addEventListener("blur", blur);
    window.addEventListener("mousemove", hover);
    return () => {
      music.pause();
      focusTarget.removeEventListener("focus", focus);
      focusTarget.removeEventListener("blur", blur);
      window.removeEventListener("mousemove", hover);
    };
  });
  return <div class="ob-screen" data-editing={shell.home.editing() && !playing() && !applet() ? "" : undefined}>
    <audio ref={music} loop hidden />
    {props.children}
    <Show when={!playing()}>
      <StatusBar captioned={captioned()} onNavigate={() => { if (applet()) shell.navigate("/", true); }} />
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
    <Show when={ANDROID}><QuickMenu /></Show>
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
    { path: "/content", component: ContentManager },
    { path: "/settings", component: SettingsPage },
    { path: "/game", component: GamePage },
  ],
});

export function OrbisApp() {
  return <Router>{Root}</Router>;
}
