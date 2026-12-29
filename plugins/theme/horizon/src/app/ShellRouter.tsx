import { Show } from "solid-js";
import { createRouter, memoryHistory, type RouteSectionProps } from "@solidjs/router";
import { css } from "../../styled-system/css";
import { AppSidebar } from "../components/AppSidebar";
import { useNavigation } from "../ui";
import { ShellProvider } from "./ShellProvider";
import { StoragePage } from "../features/storage/StoragePage";
import { SaveProfilesProvider } from "../features/saves/SaveProfiles";
import { SavesPage } from "../features/saves/SavesPage";
import { SettingsPage } from "../features/settings/SettingsPage";
import { AccountsPage } from "../features/accounts/AccountsPage";
import { ControllersPage } from "../features/controllers/ControllersPage";
import { MappingPage } from "../features/controllers/MappingPage";
import { LibraryPage } from "../features/library/LibraryPage";
import { HomePage } from "../features/home/HomePage";
import { AppsPage } from "../features/apps/AppsPage";
import { GameDetailsPage } from "../features/details/GameDetailsPage";
import { GameLayout } from "../features/game/GameLayout";
import { PlayPage } from "../features/game/PlayPage";
import { ControllerReorder } from "../features/game/ControllerReorder";
import { TextInputPrompt } from "../features/game/TextInputPrompt";
import "./ShellRouter.css";
import { InputProvider } from "./InputProvider";
import { useShell } from "./shell-context";

const history = memoryHistory("/home");
const android = window.Polymer.android;

const sidebarLayout = css({ display: "flex", height: "100%", color: "text", bg: "surface" });

function SidebarLayout(props: RouteSectionProps) {
  const shell = useShell();
  return <div class={sidebarLayout}><Show when={shell.returnPath() !== "/home"}><AppSidebar /></Show>{props.children}</div>;
}

function NotFound() {
  history.set({ value: "/", replace: true, scroll: false });
  return null;
}

const Router = createRouter({
  history,
  routes: [
    { path: "/", component: SidebarLayout, children: [
      { path: "/", component: LibraryPage, children: [
        { path: "/", component: () => null },
        { path: "/details", component: GameDetailsPage },
      ] },
      { path: "/saves", component: SavesPage },
      { path: "/storage", component: StoragePage },
      { path: "/controllers", component: ControllersPage },
      { path: "/controllers/mapping", component: MappingPage },
      { path: "/accounts", component: AccountsPage },
      { path: "/settings", component: SettingsPage },
    ] },
    { path: "/home", component: HomePage },
    ...(android ? [{ path: "/apps", component: () => <AppsPage android={android} /> }] : []),
    { path: "/controllers/order", component: () => { const shell = useShell(); return <ControllerReorder onClose={() => shell.navigate("/controllers", true)} />; } },
    { path: "/game", component: GameLayout, children: [
      { path: "/launching", component: () => null },
      { path: "/:platform/:game", children: [
        { path: "/launching", component: () => null },
        { path: "/play/:layout?", component: PlayPage },
        { path: "/reorder", component: () => <ControllerReorder /> },
      ] },
    ] },
    { path: "*404", component: NotFound },
  ],
});

export function ShellRouter() {
  return <Router>{(props) => <InputProvider><ShellProvider><SaveProfilesProvider>{props.children}</SaveProfilesProvider><TextInputPrompt source={useNavigation().fields} /></ShellProvider></InputProvider>}</Router>;
}
