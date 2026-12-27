import { DeviceStatusMonitor } from "@polymer-fe/frontend/device-status";
import { platformName } from "@polymer-fe/frontend/platform";
import { themeFolders } from "@polymer-fe/theme-shell/systems";
import { Cell } from "../engine/reactive";
import type { KeyEvent } from "../input/keys";
import { KEYS } from "../input/keys";
import { Collection, Game, METADATA_KEYS, ObjectModel, type Launcher } from "./library";

const GAMEPAD_BUTTONS = ["A", "B", "X", "Y", "L1", "L2", "L3", "R1", "R2", "R3", "Select", "Start", "Guide"];
const GAMEPAD: Readonly<Record<string, number>> = { accept: 0, cancel: 1, details: 2, filters: 3, nextPage: 7, prevPage: 4, pageUp: 5, pageDown: 8, menu: 11 };

const BINDINGS: Readonly<Record<string, readonly number[]>> = {
  accept: [KEYS.Return, KEYS.Enter], cancel: [KEYS.Escape, KEYS.Backspace], details: [KEYS.I], filters: [KEYS.F],
  left: [KEYS.Left], right: [KEYS.Right], up: [KEYS.Up], down: [KEYS.Down], nextPage: [KEYS.E, KEYS.D], prevPage: [KEYS.Q, KEYS.A], pageUp: [KEYS.PageUp], pageDown: [KEYS.PageDown], menu: [KEYS.F1],
};

/** The theme's persistent `api.memory`, kept per theme in local storage. */
class Memory {
  private values: Record<string, unknown> = {};
  private changes = new Map<string, Cell>();

  constructor(private key: string) {}

  async load() {
    try {
      this.values = JSON.parse(await localStorage.getItem(this.key) ?? "{}");
    } catch {
      this.values = {};
    }
  }

  private save() {
    void Promise.resolve(localStorage.setItem(this.key, JSON.stringify(this.values))).catch(error => console.warn("sleipnir: memory", error));
  }

  get(name: string) {
    this.watch(name);
    return this.values[name];
  }

  has(name: string) {
    this.watch(name);
    return name in this.values;
  }

  private watch(name: string) {
    if (!Cell.active) return;
    let change = this.changes.get(name);
    if (!change) this.changes.set(name, change = new Cell(undefined));
    change.read();
  }

  set(name: string, value: unknown) {
    if (typeof value !== "object" && name in this.values && Object.is(this.values[name], value)) return;
    this.values[name] = value;
    this.changes.get(name)?.notify();
    this.save();
  }

  unset(name: string) {
    if (!(name in this.values)) return;
    delete this.values[name];
    this.changes.get(name)?.notify();
    this.save();
  }
}

/** The Pegasus `api` global, filled from the Polymer library before the theme is created. */
export class PegasusApi {
  readonly collections = new ObjectModel();
  readonly allGames = new ObjectModel();
  readonly memory: Memory;
  readonly tr = "";
  private readonly status = new Cell({ battery: false, batteryStatus: 0, batteryPercent: Number.NaN, batteryCharging: false, batterySeconds: -1, batteryLifeSec: Number.NaN });
  readonly internal = { meta: { loading: false, loadingProgress: 1, log: [] }, settings: {}, system: {} };
  readonly keys = {
    ...Object.fromEntries(Object.entries(BINDINGS).map(([name, keys]) => [name, [
      ...keys.map(key => ({ key, modifiers: 0, keyCode: key, name: () => Object.keys(KEYS).find(label => KEYS[label] === key) ?? "" })),
      ...name in GAMEPAD ? [{ key: 0x100000 + GAMEPAD[name], modifiers: 0, keyCode: 0x100000 + GAMEPAD[name], name: () => `Gamepad ${GAMEPAD[name]} (${GAMEPAD_BUTTONS[GAMEPAD[name]]})` }] : [],
    ]])),
    ...Object.fromEntries(Object.entries(BINDINGS).map(([name, keys]) => [`is${name[0].toUpperCase()}${name.slice(1)}`, (event: KeyEvent) => keys.includes(event.key)])),
  };
  private games = new Map<string, Game>();

  constructor(theme: string, private launcher: Launcher) {
    this.memory = new Memory(`sleipnir.memory.${theme}`);
  }

  get device() {
    return this.status.read();
  }

  async refreshBattery() {
    const { battery } = await DeviceStatusMonitor.shared().poll();
    const previous = this.status.peek(), level = battery?.level ?? Number.NaN, charging = battery?.charging ?? false;
    if (previous.battery === !!battery && Object.is(previous.batteryPercent, level) && previous.batteryCharging === charging) return;
    this.status.write({ ...previous, battery: !!battery, batteryPercent: level, batteryCharging: charging });
  }

  async load() {
    await Promise.all([this.memory.load(), this.refreshBattery()]);
    const platforms = await window.Polymer.library.games.platforms();
    const collections = await Promise.all(platforms.map(async platform => {
      const result = await window.Polymer.library.games.list({ platforms: [platform], sort: "title", limit: 10000, metadataKeys: METADATA_KEYS });
      const games = result.games.map(game => new Game(game, this.launcher));
      for (const game of games) this.games.set(game.game.id, game);
      return new Collection(platformName(platform), themeFolders[platform] ?? platform.toLowerCase(), games);
    }));
    const filled = collections.filter(collection => (collection.property("games")!.peek() as ObjectModel).count > 0)
      .sort((a, b) => String(a.property("name")!.peek()).localeCompare(String(b.property("name")!.peek())));
    this.collections.set(filled);
    this.allGames.set([...this.games.values()].sort((a, b) => a.game.title.localeCompare(b.game.title)));
  }

  async refresh(id: string) {
    const game = this.games.get(id);
    const updated = game && await window.Polymer.library.games.get(id);
    if (game && updated) game.update(updated);
  }
}
