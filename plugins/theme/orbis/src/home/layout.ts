import { createMemo, createSignal, createStore, onCleanup } from "solid-js";
import type { ApplicationInfo } from "@polymer-fe/frontend";
import type { LibraryEntry } from "@polymer-fe/frontend/library-state";
import { WALLPAPERS } from "./wallpaper";

const KEY = "polymer.orbis.home";
export const SLOTS = 10;
export const APPLICATIONS = "folder:applications";
const SYSTEM_ITEMS = window.Polymer.android ? [APPLICATIONS, "system:settings"] : ["system:settings"];

export type Item = string | null;
export type HomePage = { id: string; wallpaper: string; overrideTheme?: string; slots: Item[] };
export type Folder = { name: string; slots: Item[] };
export type Place = { container: string; slot: number };
export type Arrangement = "title" | "recent" | "platform";
type HomeState = { ready: boolean; pages: HomePage[]; folders: Record<string, Folder> };

const empty = (): Item[] => Array<Item>(SLOTS).fill(null);
const byTitle = (a: LibraryEntry, b: LibraryEntry) => a.name.localeCompare(b.name);

export class HomeLayout {
  readonly state: HomeState;
  private readonly set: (edit: (state: HomeState) => void) => void;

  private readonly applications = createSignal(new Map<string, ApplicationInfo>());
  private readonly appSlots = createMemo(() => [...this.applications[0]().keys()]);

  constructor() {
    [this.state, this.set] = createStore<HomeState>({ ready: false, pages: [], folders: {} });
    const android = window.Polymer.android;
    if (android) {
      const refresh = () => {
        const apps = [...android.applications].sort((a, b) => a.label.localeCompare(b.label));
        this.applications[1](new Map(apps.map(app => [`android:${app.profileId}:${app.packageName}/${app.activityName}`, app])));
      };
      refresh();
      android.addEventListener("applicationschanged", refresh);
      onCleanup(() => android.removeEventListener("applicationschanged", refresh));
    }
    void this.load();
  }

  static isFolder(item: Item): item is string { return !!item?.startsWith("folder:"); }
  static isSystem(item: Item): item is string { return SYSTEM_ITEMS.some(system => system === item); }
  private static id(kind: string) { return `${kind}:${Math.random().toString(36).slice(2, 10)}`; }
  private static page(wallpaper = WALLPAPERS[0].id): HomePage { return { id: HomeLayout.id("page"), wallpaper, slots: empty() }; }

  private async load() {
    const saved = await Promise.resolve(localStorage.getItem(KEY)).catch(() => null);
    let stored: Partial<HomeState> = {};
    try { stored = JSON.parse(saved ?? "{}"); } catch { console.warn("orbis: the saved home screen could not be read"); }
    this.set(state => {
      state.pages = stored.pages ?? [];
      state.folders = stored.folders ?? {};
      if (window.Polymer.android) {
        for (const item of SYSTEM_ITEMS) if (!HomeLayout.locate(state, item)) HomeLayout.append(state, item);
      }
      state.ready = true;
    });
  }

  private change(edit: (state: HomeState) => void) {
    this.set(state => {
      edit(state);
      const { pages, folders } = state;
      void Promise.resolve(localStorage.setItem(KEY, JSON.stringify({ pages, folders }))).catch(error => console.warn("orbis: home screen", error));
    });
  }

  application(item: Item) {
    return item?.startsWith("android:") ? this.applications[0]().get(item) : undefined;
  }

  pin(item: string) {
    if (!this.application(item) || this.find(item)) return;
    this.change(state => {
      const page = state.pages.find(page => page.slots.includes(APPLICATIONS));
      const slot = page?.slots.indexOf(null) ?? -1;
      if (page && slot >= 0) page.slots[slot] = item;
      else HomeLayout.append(state, item);
    });
  }

  unpin(item: string) {
    const place = this.find(item);
    if (!place || !this.application(item)) return;
    this.change(state => {
      HomeLayout.slotsIn(state, place.container)[place.slot] = null;
      HomeLayout.prune(state);
    });
  }

  folderName(id: string) {
    return id === APPLICATIONS ? "Applications" : this.state.folders[id]?.name ?? "";
  }

  slots(container: string): Item[] {
    if (container === APPLICATIONS) return this.appSlots();
    return HomeLayout.slotsIn(this.state, container);
  }

  private static slotsIn(state: HomeState, container: string) {
    return (HomeLayout.isFolder(container) ? state.folders[container] : state.pages.find(page => page.id === container))?.slots ?? [];
  }

  find(item: string): Place | undefined {
    return HomeLayout.locate(this.state, item);
  }

  private static locate(state: HomeState, item: string): Place | undefined {
    const containers: [string, Item[]][] = [...state.pages.map(page => [page.id, page.slots] as [string, Item[]]), ...Object.entries(state.folders).map(([id, folder]) => [id, folder.slots] as [string, Item[]])];
    for (const [container, slots] of containers) {
      const slot = slots.indexOf(item);
      if (slot >= 0) return { container, slot };
    }
  }

  /** Adds bubbles for games new to the library and drops those that left it. */
  reconcile(games: readonly LibraryEntry[]) {
    const known = new Set<string>([...games.map(game => game.path), ...SYSTEM_ITEMS, ...this.appSlots(), ...Object.keys(this.state.folders)]);
    const containers = [...this.state.pages, ...Object.values(this.state.folders)];
    const placed = new Set(containers.flatMap(container => container.slots));
    const added = [...games.map(game => game.path), ...SYSTEM_ITEMS].filter(path => !placed.has(path));
    if (!added.length && [...placed].every(item => !item || known.has(item))) return;
    this.change(state => {
      const first = !state.pages.length;
      for (const { slots } of [...state.pages, ...Object.values(state.folders)])
        slots.forEach((item, slot) => { if (item && !known.has(item)) slots[slot] = null; });
      if (first) {
        state.pages.push(HomeLayout.page());
        state.pages[0].slots.splice(SLOTS - SYSTEM_ITEMS.length, SYSTEM_ITEMS.length, ...SYSTEM_ITEMS);
      }
      for (const item of added) if (!first || !HomeLayout.isSystem(item)) HomeLayout.append(state, item);
      HomeLayout.prune(state);
    });
  }

  private static append(state: HomeState, item: string) {
    const last = state.pages[state.pages.length - 1];
    const slot = last?.slots.indexOf(null) ?? -1;
    if (slot >= 0) { last.slots[slot] = item; return; }
    const page = HomeLayout.page(last?.wallpaper);
    page.slots[0] = item;
    state.pages.push(page);
  }

  private static prune(state: HomeState) {
    for (const [id, folder] of Object.entries(state.folders)) {
      for (let end = folder.slots.length; end > 0; end -= SLOTS) {
        if (!folder.slots.slice(end - SLOTS, end).some(Boolean)) folder.slots.splice(end - SLOTS, SLOTS);
      }
      if (folder.slots.length) continue;
      const place = HomeLayout.locate(state, id);
      if (place) HomeLayout.slotsIn(state, place.container)[place.slot] = null;
      delete state.folders[id];
    }
  }

  /** Drops `item` on a slot, shifting the bubbles there towards the nearest gap. */
  place(item: string, target: Place) {
    this.change(state => {
      const slots = HomeLayout.slotsIn(state, target.container);
      const source = HomeLayout.locate(state, item);
      if (!slots.length || HomeLayout.isFolder(item) && HomeLayout.isFolder(target.container)) return;
      if (source?.container !== target.container && !slots.includes(null) && HomeLayout.isFolder(target.container)) slots.push(...empty());
      if (source) HomeLayout.slotsIn(state, source.container)[source.slot] = null;
      const after = slots.indexOf(null, target.slot);
      const gap = after >= 0 ? after : slots.lastIndexOf(null);
      const displaced = gap < 0 ? slots.pop() : (slots.splice(gap, 1), null);
      slots.splice(target.slot, 0, item);
      if (displaced) HomeLayout.append(state, displaced);
      HomeLayout.prune(state);
    });
  }

  /** Trades `item` with the bubble at `target` on the same page or folder. */
  swap(item: string, target: Place) {
    this.change(state => {
      const source = HomeLayout.locate(state, item), slots = HomeLayout.slotsIn(state, target.container);
      if (source?.container !== target.container) return;
      slots[source.slot] = slots[target.slot];
      slots[target.slot] = item;
    });
  }

  /** Puts `item` in a folder with the bubble at `target`, making the folder if that bubble isn't one. */
  group(item: string, target: Place, name: string) {
    const other = this.slots(target.container)[target.slot];
    if (!other || other === item || HomeLayout.isFolder(item) || HomeLayout.isFolder(target.container)) return false;
    if (other === APPLICATIONS) return false;
    this.change(state => {
      const source = HomeLayout.locate(state, item);
      if (source) HomeLayout.slotsIn(state, source.container)[source.slot] = null;
      let folder = other;
      if (!HomeLayout.isFolder(other)) {
        folder = HomeLayout.id("folder");
        state.folders[folder] = { name, slots: [other, ...empty().slice(1)] };
        HomeLayout.slotsIn(state, target.container)[target.slot] = folder;
      }
      const { slots } = state.folders[folder];
      if (!slots.includes(null)) slots.push(...empty());
      slots[slots.indexOf(null)] = item;
      HomeLayout.prune(state);
    });
    return true;
  }

  /** Wraps the bubble at `place` in a folder of its own. */
  wrap(place: Place, name: string) {
    const folder = HomeLayout.id("folder");
    this.change(state => {
      const slots = HomeLayout.slotsIn(state, place.container);
      state.folders[folder] = { name, slots: [slots[place.slot], ...empty().slice(1)] };
      slots[place.slot] = folder;
    });
    return folder;
  }

  /** Moves a bubble out of its folder, to the free slot nearest the folder. */
  eject(item: string) {
    const place = this.find(item), folder = place && this.find(place.container);
    if (!folder) return;
    const slots = this.slots(folder.container);
    const free = slots.indexOf(null, folder.slot);
    this.place(item, { container: folder.container, slot: free >= 0 ? free : Math.max(0, slots.lastIndexOf(null)) });
  }

  rename(folder: string, name: string) {
    this.change(state => { state.folders[folder].name = name; });
  }

  resetWallpaperOverrides() {
    if (this.state.pages.some(page => page.overrideTheme)) this.change(state => {
      for (const page of state.pages) delete page.overrideTheme;
    });
  }

  setWallpaper(page: number, wallpaper: string, overrideTheme?: string) {
    this.change(state => {
      state.pages[page].wallpaper = wallpaper;
      state.pages[page].overrideTheme = overrideTheme;
    });
  }

  addPage(index: number) {
    this.change(state => { state.pages.splice(index, 0, HomeLayout.page(state.pages[Math.max(0, index - 1)]?.wallpaper)); });
  }

  removeEmptyPages() {
    if (this.state.pages.every(page => page.slots.some(Boolean))) return;
    this.change(state => { state.pages = state.pages.filter(page => page.slots.some(Boolean)); });
  }

  /** Lays every game out again, dissolving folders. */
  arrange(arrangement: Arrangement, games: readonly LibraryEntry[], playedAt: (path: string) => number) {
    const pinned = this.appSlots().filter(item => this.find(item));
    this.change(state => {
      state.folders = {};
      state.pages = [];
      const sorted = [...games].sort(byTitle);
      if (arrangement === "recent") sorted.sort((a, b) => playedAt(b.path) - playedAt(a.path));
      const platforms = arrangement === "platform" ? [...new Set(sorted.map(game => game.platform))].sort() : [null];
      platforms.forEach((platform, index) => {
        state.pages.push(HomeLayout.page(WALLPAPERS[index % WALLPAPERS.length].id));
        for (const game of sorted) if (!platform || game.platform === platform) HomeLayout.append(state, game.path);
      });
      for (const item of [...SYSTEM_ITEMS, ...pinned]) HomeLayout.append(state, item);
    });
  }
}
