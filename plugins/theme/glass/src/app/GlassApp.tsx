import { For, Show, createEffect, createMemo, onCleanup, onMount, type ParentProps } from "solid-js";
import { DelegatedEvents, Portal, delegateEvents } from "solid-js/web";
import { MemoryRouter, Route, createMemoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { NavigationController, NavigationProvider, useNavigation } from "../ui/input";
import { TextPrompt } from "../pages/game/TextPrompt";
import { LibraryPage } from "../pages/LibraryPage";
import { GamePage } from "../pages/game/GamePage";
import { SettingsWindow } from "../pages/SettingsPage";
import { MACOS, OverlayMount, dragArea } from "../ui/controls";
import { ShellProvider, useShell } from "./shell";

const history = createMemoryHistory();
const TOAST_MS = 4000;
const HEADER = 78;

function Toasts() {
  const shell = useShell();
  const visible = createMemo(() => Object.values(shell.state.notifications).filter(item => !item.dismissed).slice(-3));
  createEffect(() => {
    const settled = visible().filter(item => item.state !== "running");
    if (!settled.length) return;
    const timer = setTimeout(() => settled.forEach(item => shell.notifications.dismiss(item.id)), TOAST_MS);
    onCleanup(() => clearTimeout(timer));
  });
  return <div class="gl-toasts"><For each={visible()}>{item =>
    <div class="gl-toast" data-state={item.state}>
      <Show when={item.icon}>{icon => <img src={icon()} alt="" />}</Show>
      <div><strong>{item.title}</strong><span>{item.message}</span></div>
    </div>
  }</For></div>;
}

function adopt(target: Document, className: string) {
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
  target.body.className = className;
  useNavigation().track(target);
  delegateEvents([...DelegatedEvents], target);
}

function GameWindow(props: { window: Window }) {
  const target = props.window.document;
  adopt(target, "gl-game-window");
  return <Portal mount={target.body}><OverlayMount.Provider value={target.body}><GamePage /></OverlayMount.Provider></Portal>;
}

function SettingsHost(props: { window: Window }) {
  const target = props.window.document;
  adopt(target, "gl-settings-window");
  return <Portal mount={target.body}><OverlayMount.Provider value={target.body}><SettingsWindow window={props.window} /></OverlayMount.Provider></Portal>;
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
    <Show when={shell.gameWindow()} keyed>{opened => <GameWindow window={opened} />}</Show>
    <Show when={shell.settingsWindow()} keyed>{opened => <SettingsHost window={opened} />}</Show>
    <div class="gl-fade" data-on={shell.state.cover || undefined}>
      <Show when={shell.download()} fallback={<Show when={shell.state.cover && loading()}>{label => <p>{label()}…</p>}</Show>}>{download =>
        <div class="gl-download" role="progressbar" aria-label={download().label} aria-valuenow={download().percent ?? undefined}>
          <p>{download().label}{download().percent === null ? "…" : ` · ${download().percent}%`}</p>
          <div class="gl-progress" data-indeterminate={download().percent === null || undefined}><div style={{ width: `${download().percent ?? 100}%` }} /></div>
        </div>
      }</Show>
    </div>
    <TextPrompt source={useNavigation().fields} />
    <Toasts />
  </div>;
}

function Root(props: ParentProps) {
  const navigation = new NavigationController();
  const source = new InputActionSource(window.Polymer, navigation);
  onMount(() => { source.start(); onCleanup(() => source.dispose()); });
  return <NavigationProvider controller={navigation}><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
}

export function GlassApp() {
  return <MemoryRouter history={history} root={Root}>
    <Route path="/" component={LibraryPage} />
    <Route path="/game" component={GamePage} />
  </MemoryRouter>;
}
