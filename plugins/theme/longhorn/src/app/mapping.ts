import type { InputLayout, InputMapping, InputState, MappingScope, ResolvedInputMapping } from "@polymer-fe/frontend";
import type { CaptureOverlay, MenuEntry, MenuPage } from "../render/menu";

const KEYBOARD = "keyboardMouse";
const THRESHOLD = 0.6;
const ARM_MS = 150;
const IDLE_MS = 10000;

export type MappingHost = Readonly<{
  capture(page: MenuPage): CaptureOverlay;
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export class MappingMenu {
  private controllers = window.Polymer.controllers;
  private source = KEYBOARD;
  private layout: InputLayout | undefined;
  private mapping: ResolvedInputMapping | null = null;

  constructor(private host: MappingHost, console?: string) {
    const layouts = this.controllers.layouts;
    this.layout = layouts.find(layout => console && layout.consoles.includes(console)) ?? layouts[0];
    void this.load();
  }

  private get scope(): MappingScope {
    return { kind: "source", source: this.source === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: this.source } };
  }

  private get device() {
    return this.controllers.devices.find(device => device.id === this.source);
  }

  private async load() {
    this.mapping = null;
    await this.apply(this.layout && this.controllers.getMapping(this.scope, this.layout.id));
  }

  private async apply(change: Promise<ResolvedInputMapping> | undefined) {
    if (!change) return false;
    try {
      this.mapping = await change;
      return true;
    } catch (error) {
      this.host.failed("Controller mapping", error);
      return false;
    } finally {
      this.host.refresh();
    }
  }

  private write(change: Partial<InputMapping>) {
    const { mapping, layout } = this;
    if (!mapping || !layout) return Promise.resolve(false);
    return this.apply(this.controllers.setMapping(this.scope, layout.id, { mode: mapping.mode, orientation: mapping.orientation, overrides: mapping.overrides, ...change }));
  }

  page(): MenuPage {
    const menu = this;
    return {
      title: "Controller mapping",
      get entries(): MenuEntry[] {
        const { controllers, layout, mapping } = menu;
        const entries: MenuEntry[] = [
          { kind: "choice", label: "Controller", value: menu.source, choices: [{ value: KEYBOARD, label: "Keyboard and mouse" }, ...controllers.devices.map(device => ({ value: device.id, label: device.name }))], change: value => { menu.source = value; void menu.load(); } },
          { kind: "choice", label: "Layout", value: layout?.id ?? "", choices: controllers.layouts.map(candidate => ({ value: candidate.id, label: candidate.name })), change: value => { menu.layout = controllers.layouts.find(candidate => candidate.id === value); void menu.load(); } },
        ];
        if (!layout || !mapping) return entries;
        if (menu.device) entries.push({ kind: "choice", label: "Button layout", value: mapping.mode ?? "name", choices: [{ value: "name", label: "Match names" }, { value: "position", label: "Match positions" }], change: value => void menu.write({ mode: value as "name" | "position" }) });
        entries.push({ kind: "action", label: "Configure all", run: () => menu.capture(layout.elements.map(element => element.key), 0) });
        for (const element of layout.elements) entries.push({ kind: "action", label: `${element.label}: ${menu.describe(mapping.bindings[element.key])}`, run: () => menu.capture([element.key], 0) });
        if (mapping.inherited !== "default") entries.push({ kind: "action", label: "Reset to default", run: () => void menu.apply(controllers.resetMapping(menu.scope, layout.id).then(() => controllers.getMapping(menu.scope, layout.id))) });
        return entries;
      },
    };
  }

  private describe(source: string | undefined) {
    if (!source || source === "none") return "None";
    return source.replace(/^key\.(Key|Digit)?/, "").replace(/^mouse\.button\./, "Mouse ").replace(/^button\./, "").replace(/^directional\./, "D-pad ").replace(/^analog\.stick\./, "Stick ").replaceAll(".", " ").toUpperCase();
  }

  private capture(keys: readonly string[], step: number) {
    const { layout, mapping } = this;
    const key = keys[step], device = this.device;
    if (!layout || !mapping || key === undefined) return;
    const label = layout.elements.find(element => element.key === key)?.label ?? key;
    const player = device && this.controllers.players.find(candidate => candidate.controller?.id === device.id)?.index;
    if (device && player === undefined) {
      this.host.failed("Controller mapping", `${device.name} is not assigned to a player. Connect it first.`);
      return;
    }
    const overlay = this.host.capture({
      title: keys.length > 1 ? `Configure ${step + 1} / ${keys.length}` : "Configure input",
      text: `${device ? `Press a button or move a stick on ${device.name}` : "Press a key or mouse button"} for\n${label}\n\nCurrently ${this.describe(mapping.bindings[key])}\n${device ? "Wait 10 seconds" : "Press Escape or wait 10 seconds"} to cancel`,
      entries: [],
    });
    const armed = performance.now() + ARM_MS;
    let released = false, done = false;
    const finish = (source?: string) => {
      if (done) return;
      done = true;
      clearTimeout(idle);
      window.removeEventListener("keydown", keyboard, true);
      window.removeEventListener("mousedown", mouse, true);
      window.Polymer.input.removeEventListener("input", pad);
      setTimeout(() => {
        overlay.close();
        if (source) void this.write({ overrides: { ...this.mapping?.overrides, [key]: source } }).then(ok => ok && step + 1 < keys.length && this.capture(keys, step + 1));
      });
    };
    const idle = setTimeout(() => finish(), IDLE_MS);
    const keyboard = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (device || event.repeat || !event.code || performance.now() < armed) return;
      finish(event.code === "Escape" ? undefined : `key.${event.code}`);
    };
    const mouse = (event: MouseEvent) => {
      if (device || performance.now() < armed) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      finish(`mouse.button.${event.button}`);
    };
    const pad = (event: Event) => {
      if ((event as CustomEvent<{ index: number }>).detail.index !== player) return;
      const state = window.Polymer.input.get(player);
      const source = state && this.padSource(state);
      if (!source) released = true;
      else if (released) finish(source);
    };
    window.addEventListener("keydown", keyboard, true);
    window.addEventListener("mousedown", mouse, true);
    if (device) window.Polymer.input.addEventListener("input", pad);
  }

  private padSource(state: InputState) {
    const { pad } = this.controllers;
    const bit = pad.buttons.findIndex((_, index) => (state.buttons >>> index) & 1);
    if (bit >= 0) return pad.buttons[bit];
    for (const [[x, y], side] of [[state.leftStick, "left"], [state.rightStick, "right"]] as const) {
      if (Math.abs(x) > THRESHOLD) return `analog.stick.${side}.x${x > 0 ? "+" : "-"}`;
      if (Math.abs(y) > THRESHOLD) return `analog.stick.${side}.y${y > 0 ? "+" : "-"}`;
    }
    if (state.leftTrigger > THRESHOLD) return "trigger.left";
    if (state.rightTrigger > THRESHOLD) return "trigger.right";
    return undefined;
  }
}
