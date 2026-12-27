import { createContext, useContext, type StoreSetter, type Accessor, type Context } from "solid-js";
import type { PackageConfiguration } from "@polymer-fe/frontend";
import type { GameLauncher, LaunchDownload } from "@polymer-fe/frontend/launch";
import type { PauseRegistry } from "@polymer-fe/frontend/pause";
import type { PlatformShaders } from "@polymer-fe/frontend/shaders";
import type { LibraryShowcase } from "@polymer-fe/frontend/library-state";
import type { LibraryQueryState, RecentGame, ShellModel } from "./models";

export type ShellContextValue = {
  model: ShellModel;
  games: GameLauncher;
  pauses: PauseRegistry;
  launchDownload: Accessor<LaunchDownload | null>;
  shaders: PlatformShaders;
  setModel: StoreSetter<ShellModel>;
  navigate(path: string, replace?: boolean): void;
  leavePage(): void;
  returnPath(): string;
  gamePath(page: "launching" | "play" | "reorder"): string;
  launchRecent(game: RecentGame): void;
  showDetails(game: RecentGame): void;
  launchDraft(draft?: PackageConfiguration): void;
  cancelDetails(): void;
  closeGame(resumable?: boolean): void;
  rememberGame(): void;
  queryLibrary(query: Partial<LibraryQueryState>): void;
  loadMoreGames(): void;
  showcase(path: string): Promise<LibraryShowcase>;
  importFile(handle: FileSystemHandle): Promise<void>;
};

export const ShellContext: Context<ShellContextValue | undefined> = import.meta.hot?.data.shellContext ?? createContext<ShellContextValue>();
if (import.meta.hot) import.meta.hot.data.shellContext = ShellContext;

export function useShell() {
  const context = useContext(ShellContext);
  if (!context) throw new Error("Horizon shell context is unavailable");
  return context;
}

