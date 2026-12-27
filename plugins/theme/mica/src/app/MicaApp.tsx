import { For, Show, createMemo, onSettled, type ParentProps } from "solid-js";
import { createRouter, memoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { NavRail, Button, Modal, NavigationController, NavigationProvider, Toast, TopBar, useInputScope, useNavigation } from "../ui";
import { HomePage } from "../pages/library/HomePage";
import { LibraryPage } from "../pages/library/LibraryPage";
import { DetailsPage } from "../pages/details/DetailsPage";
import { SettingsPage } from "../pages/settings/SettingsPage";
import { GamePage } from "../pages/game/GamePage";
import { MainMenu } from "../pages/menu/MainMenu";
import { StoragePage } from "../pages/storage/StoragePage";
import { SavesPage } from "../pages/saves/SavesPage";
import { MappingPage } from "../pages/controllers/MappingPage";
import { ControllerOrderModal } from "../pages/controllers/ControllerOrderModal";
import { ShaderModal } from "../pages/game/ShaderModal";
import { SaveStatesModal } from "../pages/game/SaveStatesModal";
import { TextInputModal } from "../pages/game/TextInputModal";
import { JobsPage } from "../pages/jobs/JobsPage";
import { AccountsPage } from "../pages/accounts/AccountsPage";
import { active, useJobs } from "@polymer-fe/solid/jobs";
import { ShellProvider, useShell } from "./shell";

const history = memoryHistory();

function Toasts() {
  const shell = useShell();
  const visible = createMemo(() => Object.values(shell.state.notifications).filter(item => !item.dismissed));
  return <div class="mc-toasts"><For each={visible()}>{item =>
    <Toast title={item.title} body={item.message} image={item.icon} pluginId={item.pluginId} tone={item.state === "error" ? "error" : item.state === "complete" ? "success" : "info"} onClick={() => shell.notifications.dismiss(item.id)} />
  }</For></div>;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const playing = () => location.pathname === "/game";
  const jobs = useJobs();
  const navigation = useNavigation();
  let root!: HTMLDivElement;
  const toggleMenu = () => shell.update(state => { state.menu = state.menu === "order" ? state.menu : state.menu ? null : playing() ? "quick" : "main"; });
  useInputScope(() => ({ root: document.body, handle: action => {
    if (playing()) return false;
    const active = document.activeElement;
    if (action.type === "move") return !(action.origin === "keyboard" && active?.matches("input, textarea")) && navigation.move(root, action.direction!);
    if (action.type === "activate" && active?.tagName === "BUTTON" && root.contains(active)) { (active as HTMLElement).click(); return true; }
    if (action.type !== "pause") return false;
    toggleMenu();
    return true;
  } }));
  const at = (path: string) => location.pathname === path;
  return <div ref={root} class="mc-root" data-playing={playing() || undefined}>
    <Show when={!playing()}><NavRail items={[
      { icon: "home", label: "Home", active: at("/"), run: () => shell.navigate("/") },
      { icon: "library", label: "Library", active: at("/library"), run: () => shell.navigate("/library") },
      { icon: "disc", label: "Saves", active: at("/saves"), run: () => shell.navigate("/saves") },
      { icon: "storage", label: "System Storage", active: at("/storage"), run: () => shell.navigate("/storage") },
    ]} footer={[
      { icon: "download", label: "Updates", active: at("/downloads"), badge: jobs().some(active), run: () => shell.navigate("/downloads") },
      { icon: "user", label: "Accounts", active: at("/accounts"), run: () => shell.navigate("/accounts") },
      { icon: "settings", label: "Settings", active: at("/settings"), run: () => shell.navigate("/settings") },
    ]} /></Show>
    <div class="mc-main">
      <Show when={!playing()}><TopBar search={{ label: "Search your library", value: shell.state.query.text, onInput: text => { shell.query({ text }); if (!at("/library")) shell.navigate("/library"); } }} /></Show>
      <div class="mc-content">{props.children}</div>
    </div>
    <MainMenu />
    <ControllerOrderModal />
    <ShaderModal />
    <SaveStatesModal />
    <TextInputModal />
    <TextInputModal source={useNavigation().fields} />
    <Show when={shell.launchConfirmation()}>{prompt => <Modal open title={prompt().title} description={prompt().description} onClose={() => prompt().answer(false)} buttons={<>
      <Button data-autofocus onClick={() => prompt().answer(false)}>Cancel</Button>
      <Button danger onClick={() => prompt().answer(true)}>{prompt().confirm}</Button>
    </>} />}</Show>
    <Toasts />
  </div>;
}

function Root(props: ParentProps) {
  const navigation = new NavigationController();
  const source = new InputActionSource(window.Polymer, navigation);
  onSettled(() => { source.start(); return () => source.dispose(); });
  return <NavigationProvider controller={navigation}><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
}

const Router = createRouter({
  history,
  routes: [
    { path: "/", component: HomePage },
    { path: "/library", component: LibraryPage },
    { path: "/details", component: DetailsPage },
    { path: "/settings", component: SettingsPage },
    { path: "/mapping", component: MappingPage },
    { path: "/storage", component: StoragePage },
    { path: "/saves", component: SavesPage },
    { path: "/downloads", component: JobsPage },
    { path: "/accounts", component: AccountsPage },
    { path: "/game", component: GamePage },
  ],
});

export function MicaApp() {
  return <Router>{Root}</Router>;
}
