import { For, Show, createEffect, createMemo, createResource, createSignal, onCleanup } from "solid-js";
import type { InputLayout, InputSourceSelector, InputState, ManagedControllerDevice, MappingScope, ResolvedInputMapping } from "@polymer-fe/frontend";
import { useShell } from "../../app/shell";
import { Button, Dropdown, Glass } from "../../ui/controls";
import { Systems } from "../../ui/systems";
import { useInputScope } from "../../ui/input";
import highlight from "../../assets/openemu/highlight.png";
import { ART } from "./art";

const KEYBOARD = "keyboardMouse";
const ART_POINTS = 500;
const PICK_RADIUS = 40;
const THRESHOLD = 0.6;
const ARM_MS = 150;
const POLL_MS = 30;
const IDLE_MS = 10000;
const GROUPS = [["Directional"], ["AxisPositive", "AxisNegative"], ["Button"], ["Trigger"]] as const;
const PREFERRED = "Nintendo 64";
const ARROWS: Record<string, string> = { n: "↑", s: "↓", w: "←", e: "→", "y+": "↑", "y-": "↓", "x-": "←", "x+": "→", Up: "↑", Down: "↓", Left: "←", Right: "→" };

const DIRECTIONS = ["Up", "Down", "Left", "Right"];
const rank = (label: string) => {
  const direction = DIRECTIONS.find(word => label.endsWith(` ${word}`));
  return direction ? [label.slice(0, -direction.length - 1), DIRECTIONS.indexOf(direction)] as const : [label, -1] as const;
};
const byLabel = (a: { label: string }, b: { label: string }) => {
  const [baseA, orderA] = rank(a.label), [baseB, orderB] = rank(b.label);
  return baseA.localeCompare(baseB) || orderA - orderB;
};
const capitalize = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);
const layoutName = (layout: InputLayout) => layout.name === layout.id ? layout.consoles.join(" / ") : layout.name;

class Bindings {
  private readonly controllers = window.Polymer.controllers;
  private readonly selection = createSignal<string>();
  private readonly resource;
  private busy = false;

  constructor(private readonly scope: () => MappingScope, private readonly layout: () => InputLayout | undefined, private readonly fail: (error: unknown) => void) {
    this.resource = createResource(
      () => { const layout = this.layout(); return layout ? { scope: this.scope(), id: layout.id } : false; },
      ({ scope, id }) => this.controllers.getMapping(scope, id),
    );
  }

  readonly mapping = () => this.resource[0].state === "ready" ? this.resource[0]() : undefined;
  readonly selected = () => this.selection[0]();
  readonly select = (key: string | undefined) => this.selection[1](key);
  readonly customized = () => { const mapping = this.mapping(); return mapping !== undefined && mapping.inherited !== "default"; };

  static describe(source: string | undefined) {
    if (!source || source === "none") return "—";
    const [kind, ...rest] = source.split(".");
    if (kind === "key") {
      const code = rest.join(".");
      const arrow = /^Arrow(\w+)$/.exec(code);
      return arrow ? ARROWS[arrow[1]] : code.replace(/^(Key|Digit)/, "").replace(/([a-z])([A-Z])/g, "$1 $2");
    }
    if (kind === "mouse") return rest[0] === "button" ? `Mouse ${Number(rest[1]) + 1}` : `Mouse ${rest.at(-1)!.toUpperCase()}`;
    if (kind === "button") return rest[0].length <= 2 ? rest[0].toUpperCase() : capitalize(rest[0]);
    if (kind === "directional") return `D-Pad ${ARROWS[rest.at(-1)!] ?? ""}`;
    if (kind === "analog") return `${capitalize(rest[1] ?? "")} Stick ${ARROWS[rest[2]] ?? ""}`;
    if (kind === "trigger") return `${capitalize(rest[0])} Trigger`;
    return source;
  }

  static padSource(state: InputState, buttons: readonly string[]) {
    const bit = buttons.findIndex((_, index) => (state.buttons >>> index) & 1);
    if (bit >= 0) return buttons[bit];
    for (const [[x, y], side] of [[state.leftStick, "left"], [state.rightStick, "right"]] as const) {
      if (Math.abs(x) > THRESHOLD) return `analog.stick.${side}.x${x > 0 ? "+" : "-"}`;
      if (Math.abs(y) > THRESHOLD) return `analog.stick.${side}.y${y > 0 ? "+" : "-"}`;
    }
    if (state.leftTrigger > THRESHOLD) return "trigger.left";
    if (state.rightTrigger > THRESHOLD) return "trigger.right";
    return undefined;
  }

  private async apply(change: Promise<ResolvedInputMapping>) {
    try {
      this.resource[1].mutate(await change);
      return true;
    } catch (error) {
      if (!String((error as Error)?.message ?? error).startsWith("unknown keyboard code")) this.fail(error);
      return false;
    }
  }

  readonly bind = async (source: string, order: readonly string[]) => {
    const key = this.selected(), mapping = this.mapping(), layout = this.layout();
    if (!key || !mapping || !layout || this.busy) return;
    this.busy = true;
    try {
      const written = await this.apply(this.controllers.setMapping(this.scope(), layout.id, { mode: mapping.mode, orientation: mapping.orientation, overrides: { ...mapping.overrides, [key]: source } }));
      if (written) this.select(order[order.indexOf(key) + 1]);
    } finally {
      this.busy = false;
    }
  };

  readonly reset = () => {
    const layout = this.layout();
    this.select(undefined);
    if (layout) void this.controllers.resetMapping(this.scope(), layout.id).then(() => this.resource[1].refetch(), this.fail);
  };
}

export function ControlsPane() {
  const shell = useShell();
  const controllers = window.Polymer.controllers;
  const layouts = [...controllers.layouts].sort((a, b) => Number(b.id in ART) - Number(a.id in ART) || layoutName(a).localeCompare(layoutName(b)));
  const consoles = [...new Set(layouts.flatMap(layout => layout.consoles))].sort((a, b) => a.localeCompare(b));
  const systems = consoles.map(name => ({ value: name, label: name, icon: Systems.named(name) }));
  const [system, setSystem] = createSignal(consoles.includes(PREFERRED) ? PREFERRED : consoles[0] ?? "");
  const choices = createMemo(() => layouts.filter(layout => layout.consoles.includes(system())));
  const [chosen, setChosen] = createSignal<string>();
  const layout = createMemo(() => choices().find(candidate => candidate.id === chosen()) ?? choices()[0]);
  const [source, setSource] = createSignal(KEYBOARD);
  const [devices, setDevices] = createSignal<readonly ManagedControllerDevice[]>(controllers.devices);
  const changed = () => setDevices([...controllers.devices]);
  for (const event of ["statechange", "playerchange"]) controllers.addEventListener(event, changed);
  onCleanup(() => { for (const event of ["statechange", "playerchange"]) controllers.removeEventListener(event, changed); });

  const art = () => ART[layout()?.id ?? ""];
  const selector = (): InputSourceSelector => source() === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: source() };
  const bindings = new Bindings(() => ({ kind: "source", source: selector() }), layout, shell.fail);
  const elements = createMemo(() => GROUPS.flatMap(kinds => layout()?.elements.filter(element => (kinds as readonly string[]).includes(element.kind)).sort(byLabel) ?? []));
  const order = createMemo(() => elements().map(element => element.key));
  const player = () => controllers.players.find(candidate => candidate.controller?.id === source())?.index;
  const switchTo = (change: () => void) => { bindings.select(undefined); change(); };

  let root!: HTMLDivElement, list!: HTMLDivElement;
  createEffect(() => { if (bindings.selected()) list.querySelector<HTMLElement>(".gl-binding[aria-current]")?.scrollIntoView?.({ block: "nearest" }); });
  useInputScope(() => ({ root, enabled: bindings.selected() !== undefined, overlay: true, handle: action => {
    if (action.type === "back" && action.origin === "keyboard") bindings.select(undefined);
    return true;
  } }));
  createEffect(() => {
    if (!bindings.selected()) return;
    const armed = performance.now() + ARM_MS;
    const idle = setTimeout(() => bindings.select(undefined), IDLE_MS);
    onCleanup(() => clearTimeout(idle));
    if (source() === KEYBOARD) {
      const key = (event: KeyboardEvent) => {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (event.repeat || performance.now() < armed) return;
        if (event.code === "Escape") bindings.select(undefined);
        else void bindings.bind(`key.${event.code}`, order());
      };
      const owner = root.ownerDocument;
      owner.addEventListener("keydown", key, true);
      onCleanup(() => owner.removeEventListener("keydown", key, true));
      return;
    }
    let released = false;
    const poll = setInterval(() => {
      const index = player();
      const state = index === undefined ? null : window.Polymer.input.get(index);
      if (!state) return;
      const pressed = Bindings.padSource(state, controllers.pad.buttons);
      if (!pressed) released = true;
      else if (released && performance.now() >= armed) { released = false; void bindings.bind(pressed, order()); }
    }, POLL_MS);
    onCleanup(() => clearInterval(poll));
  });

  const pick = (event: MouseEvent) => {
    const current = art();
    if (!current) return;
    const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const x = (event.clientX - bounds.left) / bounds.width * ART_POINTS, y = (1 - (event.clientY - bounds.top) / bounds.height) * ART_POINTS;
    const nearest = Object.entries(current.positions)
      .filter(([key]) => order().includes(key))
      .map(([key, [px, py]]) => ({ key, distance: Math.hypot(px - x, py - y) }))
      .sort((a, b) => a.distance - b.distance)[0];
    if (nearest && nearest.distance < PICK_RADIUS) bindings.select(nearest.key);
  };
  const spot = () => { const key = bindings.selected(); return key ? art()?.positions[key] : undefined; };
  const prompt = () => source() === KEYBOARD ? "Press a key…" : player() === undefined ? "Not assigned" : "Press a button…";

  return <div ref={root} class="gl-controls">
    <div class="gl-controls-art" onClick={pick}>
      <Show when={art()}>{current => <>
        <img class="gl-controls-pad" src={current().image} alt={layout() ? layoutName(layout()!) : ""} />
        <Show when={spot()}>{point => <img class="gl-controls-highlight" src={highlight} alt="" style={{ left: `${point()[0] / ART_POINTS * 100}%`, top: `${(1 - point()[1] / ART_POINTS) * 100}%` }} />}</Show>
      </>}</Show>
    </div>
    <div class="gl-controls-side">
      <Dropdown label="System" value={system()} options={systems} onChange={name => switchTo(() => { setSystem(name); setChosen(undefined); })} />
      <div class="gl-controls-box gl-surface">
        <Glass />
        <Dropdown label="Controller" glass={false} value={layout()?.id ?? ""} options={choices().map(item => ({ value: item.id, label: layoutName(item) }))} onChange={id => switchTo(() => setChosen(id))} />
        <div class="gl-controls-heading"><span>Gameplay Buttons</span><Show when={bindings.customized()}><Button tone="bare" label="Reset" onClick={bindings.reset} /></Show></div>
        <div ref={list} class="gl-controls-list">
          <For each={elements()}>{element => <button type="button" class="gl-binding" aria-current={bindings.selected() === element.key || undefined}
            onClick={() => bindings.select(bindings.selected() === element.key ? undefined : element.key)}>
            <span class="gl-binding-label">{element.label}:</span>
            <span class="gl-binding-value">{bindings.selected() === element.key ? prompt() : Bindings.describe(bindings.mapping()?.bindings[element.key])}</span>
          </button>}</For>
        </div>
        <div class="gl-controls-input">
          <span>Input:</span>
          <Dropdown label="Input" glass={false} value={source()} options={[{ value: KEYBOARD, label: "Keyboard" }, ...devices().map(device => ({ value: device.id, label: device.name }))]} onChange={id => switchTo(() => setSource(id))} />
        </div>
      </div>
    </div>
  </div>;
}
