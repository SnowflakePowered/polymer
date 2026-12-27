import { Show } from "solid-js";
import { MemoryRouter, Route, createMemoryHistory, useLocation, type RouteSectionProps } from "@solidjs/router";
import { css } from "../../styled-system/css";
import { AppSidebar } from "../components/AppSidebar";
import { ActionHints, useNavigation } from "../ui";
import { ShellProvider } from "./ShellProvider";
import { StoragePage } from "../features/storage/StoragePage";
import { SavesPage } from "../features/saves/SavesPage";
import { SettingsPage } from "../features/settings/SettingsPage";
import { AccountsPage } from "../features/accounts/AccountsPage";
import { ControllersPage } from "../features/controllers/ControllersPage";
import { MappingPage } from "../features/controllers/MappingPage";
import { LibraryPage } from "../features/library/LibraryPage";
import { HomePage } from "../features/home/HomePage";
import { GameDetailsPage } from "../features/details/GameDetailsPage";
import { GameLayout } from "../features/game/GameLayout";
import { PlayPage } from "../features/game/PlayPage";
import { ControllerReorder } from "../features/game/ControllerReorder";
import { TextInputPrompt } from "../features/game/TextInputPrompt";
import "./ShellRouter.css";
import { InputProvider } from "./InputProvider";
import { useShell } from "./shell-context";

const history = createMemoryHistory();
history.set({ value: "/home", replace: true, scroll: false });

const sidebarLayout = css({ display: "flex", height: "100%", color: "text", bg: "surface" });

function SidebarLayout(props: RouteSectionProps) {
  const shell = useShell();
  return <div class={sidebarLayout}><Show when={shell.returnPath() !== "/home"}><AppSidebar /></Show>{props.children}</div>;
}

function NotFound() {
  history.set({ value: "/", replace: true, scroll: false });
  return null;
}

export function ShellRouter() {
  return <MemoryRouter history={history} root={(props) => <InputProvider><ShellProvider>{props.children}<TextInputPrompt source={useNavigation().fields} /><Show when={!/^\/(game|home|settings)/.test(useLocation().pathname)}><ActionHints floating /></Show></ShellProvider></InputProvider>}>
    <Route path="/" component={SidebarLayout}>
      <Route path="/" component={LibraryPage}>
        <Route path="/" component={() => null} />
        <Route path="/details" component={GameDetailsPage} />
      </Route>
      <Route path="/saves" component={SavesPage} />
      <Route path="/storage" component={StoragePage} />
      <Route path="/controllers" component={ControllersPage} />
      <Route path="/controllers/mapping" component={MappingPage} />
      <Route path="/accounts" component={AccountsPage} />
      <Route path="/settings" component={SettingsPage} />
    </Route>
    <Route path="/home" component={HomePage} />
    <Route path="/controllers/order" component={() => { const shell = useShell(); return <ControllerReorder onClose={() => shell.navigate("/controllers", true)} />; }} />
    <Route path="/game" component={GameLayout}>
      <Route path="/launching" component={() => null} />
      <Route path="/:platform/:game">
        <Route path="/launching" component={() => null} />
        <Route path="/play/:layout?" component={PlayPage} />
        <Route path="/reorder" component={() => <ControllerReorder />} />
      </Route>
    </Route>
    <Route path="*404" component={NotFound} />
  </MemoryRouter>;
}
