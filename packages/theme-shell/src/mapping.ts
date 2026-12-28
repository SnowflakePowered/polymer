import type { InputLayout, MappingScope } from "@polymer-fe/frontend";
import { InputCapture, MappingController, capturePrompt, isMotion, sourceLabel } from "@polymer-fe/frontend/mapping";
import type { CaptureOverlay, MenuEntry, MenuPage } from "./menu";

const KEYBOARD = "keyboardMouse";

export type MappingHost = Readonly<{
  capture(page: MenuPage): CaptureOverlay;
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export type MappingBinding = Readonly<{ layout: string; key: string; source: string; device: string }>;

export class MappingMenu {
  private readonly controllers = window.Polymer.controllers;
  private readonly editor = new MappingController(this.controllers);
  private source = window.Polymer.controllers.availability.keyboardMouse === "available" ? KEYBOARD : window.Polymer.controllers.devices[0]?.id ?? KEYBOARD;
  private layout: InputLayout | undefined;

  private fixed: boolean;

  constructor(private host: MappingHost, target?: string | { source: string; layout: InputLayout }) {
    this.fixed = typeof target === "object";
    if (typeof target === "object") {
      this.layout = target.layout;
      this.source = target.source;
    } else {
      const layouts = this.controllers.layouts;
      this.layout = layouts.find(layout => target && layout.consoles.includes(target)) ?? layouts[0];
    }
    this.editor.addEventListener("change", this.changed);
    void this.load();
  }

  private readonly changed = () => {
    if (this.editor.error) this.host.failed("Controller mapping", this.editor.error);
    this.host.refresh();
  };

  private get scope(): MappingScope {
    return { kind: "source", source: this.source === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: this.source } };
  }

  private get device() {
    return this.controllers.devices.find(device => device.id === this.source);
  }

  private load() {
    return this.editor.load(this.scope, this.layout);
  }

  page(): MenuPage {
    const menu = this;
    return {
      title: menu.fixed ? menu.layout!.name : "Controller mapping",
      detail: menu.fixed,
      get text() { return menu.fixed && !menu.editor.mapping ? menu.editor.error ?? "Loading buttons…" : undefined; },
      closed: () => menu.editor.removeEventListener("change", menu.changed),
      get entries(): MenuEntry[] {
        const { controllers, layout } = menu;
        const mapping = menu.editor.mapping;
        const entries: (MenuEntry & { binding?: MappingBinding })[] = menu.fixed ? [] : [
          { kind: "choice", label: "Controller", value: menu.source, choices: [...(controllers.availability.keyboardMouse === "available" ? [{ value: KEYBOARD, label: "Keyboard and mouse" }] : []), ...controllers.devices.map(device => ({ value: device.id, label: device.name }))], change: value => { menu.source = value; void menu.load(); } },
          { kind: "choice", label: "Layout", value: layout?.id ?? "", choices: controllers.layouts.map(candidate => ({ value: candidate.id, label: candidate.name })), change: value => { menu.layout = controllers.layouts.find(candidate => candidate.id === value); void menu.load(); } },
        ];
        if (!layout || !mapping) return entries;
        if (menu.device) entries.push({ kind: "choice", label: "Button layout", value: mapping.mode ?? "name", choices: [{ value: "name", label: "Match names" }, { value: "position", label: "Match positions" }], change: value => void menu.editor.setMode(value as "name" | "position") });
        entries.push({ kind: "action", label: "Configure all", run: () => menu.capture(layout.elements.map(element => element.key).filter(key => !isMotion(key)), 0) });
        for (const element of layout.elements) {
          const source = mapping.bindings[element.key] ?? "none";
          entries.push({
            kind: "action", label: menu.fixed ? element.label : element.label + ": " + sourceLabel(source),
            binding: { layout: layout.id, key: element.key, source, device: menu.source },
            run: () => menu.capture([element.key], 0),
          });
        }
        if (menu.editor.customized) entries.push({ kind: "action", label: "Reset to default", run: () => void menu.editor.reset() });
        return entries;
      },
    };
  }

  private capture(keys: readonly string[], step: number) {
    const { layout } = this, mapping = this.editor.mapping;
    const key = keys[step], device = this.device;
    if (!layout || !mapping || key === undefined) return;
    if (device && InputCapture.player(device) === undefined) {
      this.host.failed("Controller mapping", `${device.name} is not assigned to a player. Connect it first.`);
      return;
    }
    const label = this.editor.label(key);
    let active: InputCapture | undefined;
    const overlay = this.host.capture({
      title: keys.length > 1 ? `Configure ${step + 1} / ${keys.length}` : "Configure input",
      text: `${device ? capturePrompt(key, device.name) : "Press a key or mouse button"} for\n${label}\n\nCurrently ${sourceLabel(mapping.bindings[key] ?? "none")}\n${device ? "Wait 10 seconds" : "Press Escape or wait 10 seconds"} to cancel`,
      entries: [],
      closed: () => active?.dispose(),
    });
    active = new InputCapture({
      device,
      control: key,
      onCapture: source => setTimeout(() => {
        overlay.close();
        void this.editor.write({ overrides: { ...this.editor.mapping?.overrides, [key]: source } })
          .then(ok => ok && step + 1 < keys.length && this.capture(keys, step + 1));
      }),
      onClose: () => setTimeout(() => overlay.close()),
    });
  }
}
