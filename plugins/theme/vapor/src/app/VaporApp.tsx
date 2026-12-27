import { For, Show, createTrackedEffect, createMemo, onSettled, type ParentProps } from "solid-js";
import { createRouter, memoryHistory, useLocation } from "@solidjs/router";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { FooterLegend, Button, Modal, NavigationController, NavigationProvider, Toast, TopBar, useInputScope, useNavigation } from "../ui";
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
  return <div class="vp-toasts"><For each={visible()}>{item =>
    <Toast title={item.title} body={item.message} image={item.icon} pluginId={item.pluginId} tone={item.state === "error" ? "error" : item.state === "complete" ? "success" : "info"} onClick={() => shell.notifications.dismiss(item.id)} />
  }</For></div>;
}

function Frame(props: ParentProps) {
  const shell = useShell();
  const location = useLocation();
  const playing = () => location.pathname === "/game";
  const jobs = useJobs();
  const navigation = useNavigation();
  createTrackedEffect(() => { navigation.quiet = playing() && !shell.state.menu; });
  const toggleMenu = () => shell.update(state => { state.menu = state.menu === "order" ? state.menu : state.menu ? null : playing() ? "quick" : "main"; });
  useInputScope(() => ({ root: document.body, handle: action => {
    if (playing()) return false;
    if (action.type === "move" && action.direction === "left" && !document.activeElement?.matches("input, textarea")) {
      shell.update(state => { state.menu = "main"; });
      return true;
    }
    if (action.type !== "pause") return false;
    toggleMenu();
    return true;
  } }));
  return <div class="vp-root" data-playing={playing() || undefined}>
    <Show when={!playing()}><TopBar actions={[
      ...jobs().some(active) ? [{ icon: "download" as const, label: "Updates", run: () => shell.navigate("/downloads") }] : [],
      { icon: "search", label: "Library", run: () => shell.navigate("/library") }, { icon: "settings", label: "Settings", run: () => shell.navigate("/settings") },
    ]} /></Show>
    <div class="vp-content">{props.children}</div>
    <Show when={!playing() || shell.state.menu}><FooterLegend menuLabel="Menu" onMenu={toggleMenu} /></Show>
    <MainMenu />
    <ControllerOrderModal />
    <ShaderModal />
    <SaveStatesModal />
    <TextInputModal />
    <TextInputModal source={navigation.fields} />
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
  return <NavigationProvider controller={navigation}><navigation.sounds.Players /><ShellProvider><Frame>{props.children}</Frame></ShellProvider></NavigationProvider>;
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

export function VaporApp() {
  return <Router>{Root}</Router>;
}
