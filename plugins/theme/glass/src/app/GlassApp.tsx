import { For, Show, createTrackedEffect, createMemo, onCleanup, onSettled, type ParentProps } from "solid-js";
import { insert, registerDelegatedRoot, unregisterDelegatedRoot } from "@solidjs/web";
import { createRouter, memoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { NavigationController, NavigationProvider, useNavigation } from "../ui/input";
import { TextPrompt } from "../pages/game/TextPrompt";
import { LibraryPage } from "../pages/LibraryPage";
import { GamePage } from "../pages/game/GamePage";
import { SettingsWindow } from "../pages/SettingsPage";
import { Button, MACOS, OverlayMount, Sheet, dragArea } from "../ui/controls";
import { ShellProvider, useShell } from "./shell";

const history = memoryHistory("/");
const TOAST_MS = 4000;
const HEADER = 78;

function Toasts() {
  const shell = useShell();
  const visible = createMemo(() => Object.values(shell.state.notifications).filter(item => !item.dismissed).slice(-3));
  createTrackedEffect(() => {
    const settled = visible().filter(item => item.state !== "running");
    if (!settled.length) return;
    const timer = setTimeout(() => settled.forEach(item => shell.notifications.dismiss(item.id)), TOAST_MS);
    return () => clearTimeout(timer);
  });
  return <div class="gl-toasts"><For each={visible()}>{item =>
    <div class="gl-toast" data-state={item.state}>
      <Show when={item.icon}>{icon => <img src={icon()} alt="" />}</Show>
      <div><strong>{item.title}</strong><span>{item.message}</span></div>
    </div>
  }</For></div>;
}

function WindowPortal(props: ParentProps<{ window: Window; class: string }>) {
  const target = props.window.document;
  for (const source of document.head.querySelectorAll("style")) {
    const style = target.createElement("style");
    style.textContent = source.textContent;
    target.head.appendChild(style);
  }
  for (const source of document.head.querySelectorAll('link[rel="stylesheet"]')) {
    const link = target.createElement("link");
    link.setAttribute("rel", "stylesheet");
    link.setAttribute("href", source.getAttribute("href") ?? "");
    target.head.appendChild(link);
  }
  target.body.className = props.class;
  useNavigation().track(target);
  const mount = target.body.appendChild(target.createElement("div"));
  registerDelegatedRoot(mount);
  onCleanup(() => unregisterDelegatedRoot(mount));
  insert(mount, () => <OverlayMount value={mount}>{props.children}</OverlayMount>);
  return null;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const loading = () => {
    const phase = shell.state.phase;
    if (phase.kind === "launching") return `Starting ${phase.name}`;
    if (phase.kind === "closing") return `${phase.resumable ? "Suspending" : "Closing"} ${phase.name}`;
  };
  const drag = dragArea(() => window, HEADER);
  return <div class="gl-window" onMouseDown={drag.onMouseDown} onDblClick={drag.onDblClick} data-playing={location.pathname === "/game" || undefined} data-vibrant={MACOS || undefined}>
    {props.children}
    <Show when={shell.gameWindow()} keyed>{opened => <WindowPortal window={opened} class="gl-game-window"><GamePage /></WindowPortal>}</Show>
    <Show when={shell.settingsWindow()} keyed>{opened => <WindowPortal window={opened} class="gl-settings-window"><SettingsWindow window={opened} /></WindowPortal>}</Show>
    <div class="gl-fade" data-on={shell.state.cover || undefined}>
      <Show when={shell.download()} fallback={<Show when={shell.state.cover && loading()}>{label => <p>{label()}…</p>}</Show>}>{download =>
        <div class="gl-download" role="progressbar" aria-label={download().label} aria-valuenow={download().percent ?? undefined}>
          <p>{download().label}{download().percent === null ? "…" : ` · ${download().percent}%`}</p>
          <div class="gl-progress" data-indeterminate={download().percent === null || undefined}><div style={{ width: `${download().percent ?? 100}%` }} /></div>
        </div>
      }</Show>
    </div>
    <TextPrompt source={useNavigation().fields} />
    <Show when={shell.launchConfirmation()}>{prompt => <Sheet open title={prompt().title} onClose={() => prompt().answer(false)} buttons={<>
      <Button label="Cancel" data-autofocus onClick={() => prompt().answer(false)} />
      <Button tone="destructive" label={prompt().confirm} onClick={() => prompt().answer(true)} />
    </>}><p>{prompt().description}</p></Sheet>}</Show>
    <Toasts />
  </div>;
}

function Root(props: ParentProps) {
  const navigation = new NavigationController();
  navigation.track(document);
  const source = new InputActionSource(window.Polymer, navigation);
  onSettled(() => { source.start(); return () => source.dispose(); });
  return <NavigationProvider controller={navigation}><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
}

const Router = createRouter({
  history,
  routes: [
    { path: "/", component: LibraryPage },
    { path: "/game", component: GamePage },
  ],
});

export function GlassApp() {
  return <Router>{Root}</Router>;
}
