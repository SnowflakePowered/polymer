import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import type { Library, Tile } from "./library";
import type { Collection, Preferences } from "./preferences";
import { EmulatorSettings } from "./emulator";
import { Pods } from "./pods";
import { SaveProfiles } from "./save-profiles";
import { Settings } from "./settings";

export type EditPage = MenuPage & { modal: true };

export type EditorActions = {
  input(label: string, value: string, save: (value: string) => void): void;
  play(name: string): void;
  change(): void;
  refresh(): void;
  close(): void;
  message(title: string, error: unknown): void;
  prompt(label: string, value: string, save: (name: string) => void): void;
  move(tile: Tile): void;
  open(folder: Tile): void;
  launch(tile: Tile): void;
};

export class Editor {
  constructor(private prefs: Preferences, private library: Library, private actions: EditorActions) {}

  page(tile: Tile, parent: string): MenuPage & { tile: Tile } {
    const editor = this;
    return {
      tile,
      get title() { return editor.library.get(tile.id)?.title ?? tile.title; },
      get entries() { return editor.entries(editor.library.get(tile.id) ?? tile, parent); },
    };
  }

  private entries(tile: Tile, parent: string): MenuEntry[] {
    const editor = this;
    const actions: MenuEntry[] = [
      { kind: "action", label: tile.folder ? "Open folder" : "Launch", run: () => {
        this.actions.close();
        if (tile.folder) this.actions.open(tile);
        else this.actions.launch(tile);
      } },
      { kind: "submenu", label: "Edit", open: (): EditPage => {
        this.actions.play("open_edit");
        return {
          modal: true, title: tile.folder ? "Edit folder" : tile.game ? "Edit game" : "Edit shortcut",
          get entries() { return editor.fields(editor.library.get(tile.id) ?? tile); },
        };
      } },
    ];
    if (tile.selected) actions.push(this.emulator(tile));
    if (tile.game) actions.push(...this.game(tile, parent));
    if ((tile.folder || tile.id.startsWith("pod:")) && tile.id !== "all" && !this.prefs.hiddenFolders.includes(tile.id)) actions.push({ kind: "action", label: "Hide from Home", run: () => {
      this.actions.close();
      this.prefs.hiddenFolders.push(tile.id);
      this.actions.change();
    } });
    return actions;
  }

  private fields(tile: Tile): MenuEntry[] {
    const custom = this.prefs.folders.find(group => group.id === tile.id);
    const editor = this;
    const actions: MenuEntry[] = [
      ...(tile.folder ? [{ kind: "submenu" as const, label: "Folder details", open: () => this.details(tile) }] : []),
      { kind: "action", label: "Move tile", run: () => { this.actions.close(); this.actions.move(tile); } },
      { kind: "action", label: "Rename", run: () => this.actions.prompt(tile.folder ? "Folder name" : tile.game ? "Game name" : "Shortcut name", tile.title, name => {
        if (custom) custom.name = name;
        else this.prefs.names[tile.id] = name;
        this.actions.change();
      }) },
      { kind: "submenu", label: "Edit artwork", open: (): EditPage => ({
        modal: true, title: "Edit artwork", get entries() { return editor.artwork(tile); },
      }) },
    ];
    const launch = tile.game?.launchables.find(item => item.uri === tile.selected?.path);
    if (launch) actions.push({ kind: "submenu", label: "Save profile", open: () => new SaveProfiles(launch, this.prefs, this.actions) });
    if (this.prefs.names[tile.id]) actions.push({ kind: "action", label: "Restore original name", run: () => {
      delete this.prefs.names[tile.id];
      this.actions.change();
    } });
    if (custom) actions.push(...this.custom(custom));
    return actions;
  }

  private details(tile: Tile): MenuPage {
    const minutes = Math.floor(tile.seconds / 60);
    const info = [tile.subtitle, tile.plays + (tile.plays === 1 ? " play" : " plays") + "  ·  " + Math.floor(minutes / 60) + " h " + minutes % 60 + " min"];
    if (tile.last) info.push("Last played  ·  " + new Date(tile.last).toLocaleDateString());
    const fields: Record<string, string> = { "meta.genre": "Genre", "meta.developer": "Developer", "meta.publisher": "Publisher", "meta.releasedate": "Release" };
    for (const row of tile.game?.metadata ?? []) {
      if (fields[row.key] && row.data.kind === "scalar") info.push(fields[row.key] + "  ·  " + row.data.value);
    }
    return { title: tile.title, text: info.join("\n"), entries: [
      { kind: "action", label: "Done", run: this.actions.close },
    ] };
  }

  private game(tile: Tile, parent: string): MenuEntry[] {
    const actions: MenuEntry[] = [
      ...this.quick(tile),
      Settings.section("Add to folder", () => [
        ...this.groups(tile),
        { kind: "action", label: "New folder", run: () => this.create(tile) },
      ]),
      Settings.toggle("Hidden", !!tile.hidden, value => {
        this.actions.close();
        this.set(tile, "user.hidden", value || null);
      }),
    ];
    const group = this.prefs.folders.find(group => group.id === parent && !group.rule);
    if (group) actions.push({ kind: "action", label: "Remove from this folder", run: () => {
      this.actions.close();
      group.games = group.games.filter(id => id !== tile.id);
      this.actions.change();
    } });
    return actions;
  }

  quick(tile: Tile): MenuEntry[] {
    return [
      { kind: "submenu", label: "Game details", open: () => this.details(tile) },
      Settings.toggle("Favorite", !!tile.favorite, value => {
        if (value) this.actions.play("favorite");
        this.set(tile, "user.favorite", value || null);
      }),
      this.membership("Pin to Home", this.prefs.pins, tile.id),
      { kind: "slider", label: "My rating", min: 0, max: 5, step: 1, value: Math.round((tile.rating ?? 0) * 5),
        format: value => value ? value + " / 5" : "—", change: value => this.set(tile, "user.rating", value ? value / 5 : null) },
    ];
  }

  private set(tile: Tile, key: string, value: boolean | number | null) {
    if (!tile.game) return;
    const previous = { favorite: tile.favorite, rating: tile.rating };
    if (key === "user.favorite") tile.favorite = !!value;
    if (key === "user.rating") tile.rating = Number(value);
    void window.Polymer.library.metadata.set(tile.game.id, key, value)
      .catch(error => {
        Object.assign(tile, previous);
        this.actions.message("Could not update game", error);
      });
  }

  emulator(tile: Tile): MenuEntry {
    return { kind: "submenu", label: "Emulator settings", open: () => new EmulatorSettings(tile, this.actions).page() };
  }

  private artwork(tile: Tile): MenuEntry[] {
    const entries: MenuEntry[] = [];
    for (const [name, key] of [["icon", tile.id], ["hero", tile.id + "/hero"]]) {
      entries.push({ kind: "action", label: "Choose " + name, run: () => {
        void this.picture(key).catch(error => {
          if (error.name !== "AbortError") this.actions.message("Artwork", error);
        });
      } });
      if (this.prefs.covers[key]) entries.push({ kind: "action", label: "Restore " + name, run: () => {
        this.prefs.cover(key);
        this.actions.change();
      } });
    }
    return entries;
  }

  private async picture(key: string) {
    const [picked] = await showOpenFilePicker({ types: [{ description: "Artwork", accept: { "image/*": [".png", ".jpg", ".jpeg", ".webp"] } }] });
    if (!picked) return;
    const file = await picked.getFile();
    const extension = file.name.match(/\.(png|jpe?g|webp)$/i)?.[1];
    if (!extension || file.size > 32 * 1024 * 1024) throw new Error("Choose a PNG, JPEG or WebP up to 32 MB.");
    const name = "art-" + Date.now().toString(36) + Math.random().toString(36).slice(2) + "." + extension;
    const root = await navigator.storage.getDirectory();
    const output = await (await root.getFileHandle(name, { create: true })).createWritable();
    await output.write(await file.arrayBuffer());
    await output.close();
    this.prefs.cover(key, "theme-data:///" + name);
    this.actions.change();
    this.actions.refresh();
  }

  private custom(group: Collection): MenuEntry[] {
    return [
      { kind: "submenu", label: "Delete folder", open: () => ({
        title: "Delete folder?", text: "Your games will stay in the library.", entries: [
          { kind: "action", label: "Cancel", run: this.actions.close },
          { kind: "action", label: "Delete " + group.name, run: () => {
            this.actions.close();
            this.prefs.folders = this.prefs.folders.filter(item => item !== group);
            delete this.prefs.orders[group.id];
            this.prefs.hiddenFolders = this.prefs.hiddenFolders.filter(id => id !== group.id);
            this.prefs.cover(group.id);
            this.prefs.cover(group.id + "/hero");
            this.actions.change();
          } },
        ],
      }) },
    ];
  }

  private membership(label: string, ids: string[], id: string, inverted = false) {
    return Settings.toggle(label, ids.includes(id) !== inverted, value => {
      const index = ids.indexOf(id);
      if (value !== inverted && index < 0) ids.push(id);
      if (value === inverted && index >= 0) ids.splice(index, 1);
      this.actions.change();
    });
  }

  groups(tile: Tile) {
    return this.prefs.folders.filter(group => !group.rule).map(group => this.membership(group.name, group.games, tile.id));
  }

  folders(): MenuEntry[] {
    return [
      { kind: "action", label: "New folder", run: () => this.create() },
      Settings.section("New smart folder", () => ["Genre", "Developer", "Publisher"].map(label => {
        const key = "meta." + label.toLowerCase();
        return { kind: "submenu", label, open: () => {
          const values = this.library.values(key);
          return {
            title: label, text: values.length ? undefined : "No games have this information yet.",
            entries: values.map(value => ({ kind: "action", label: value, run: () => this.create(undefined, { key, value }) })),
          };
        } };
      })),
      Settings.section("Show on Home", () => [...Pods.tiles(), ...this.library.folders].filter(tile => tile.id !== "all")
        .map(tile => this.membership(tile.title, this.prefs.hiddenFolders, tile.id, true))),
      ...this.library.folders.map((folder): MenuEntry => ({ kind: "action", label: folder.title, run: () => {
        this.actions.close();
        this.actions.open(folder);
      } })),
    ];
  }

  create(tile?: Tile, rule?: Collection["rule"]) {
    this.actions.prompt("New folder", rule?.value ?? "", name => {
      this.prefs.folders.push({ id: "custom:" + Date.now().toString(36) + Math.random().toString(36).slice(2), name, games: tile ? [tile.id] : [], rule });
      this.actions.change();
    });
  }
}
