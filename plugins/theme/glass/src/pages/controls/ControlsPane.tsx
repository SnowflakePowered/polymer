import { For, Show, createTrackedEffect, createMemo, createSignal } from "solid-js";
import type { InputLayout, InputSourceSelector } from "@polymer-fe/frontend";
import { InputCapture, isMotion, sourceLabel } from "@polymer-fe/frontend/mapping";
import { useInputCapture } from "@polymer-fe/solid/controllers";
import { MappingEditor } from "@polymer-fe/solid/mapping";
import { useControllerDevices } from "@polymer-fe/solid/settings";
import { useShell } from "../../app/shell";
import { Button, Dropdown, Glass } from "../../ui/controls";
import { Systems } from "../../ui/systems";
import { useInputScope } from "../../ui/input";
import highlight from "../../assets/openemu/highlight.png";
import { ART } from "./art";

const KEYBOARD = "keyboardMouse";
const ART_POINTS = 500;
const PICK_RADIUS = 40;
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

function describe(source: string | undefined) {
  if (!source || source === "none") return "—";
  if (isMotion(source)) return sourceLabel(source);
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
  const [source, setSource] = createSignal(window.Polymer.controllers.availability.keyboardMouse === "available" ? KEYBOARD : window.Polymer.controllers.devices[0]?.id ?? KEYBOARD);
  const devices = useControllerDevices();

  const art = () => ART[layout()?.id ?? ""];
  const selector = (): InputSourceSelector => source() === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: source() };
  const editor = new MappingEditor(() => ({ kind: "source", source: selector() }), layout, () => true);
  const selected = () => { const rebind = editor.rebind(); return rebind?.keys[rebind.step]; };
  const select = (key: string | undefined) => key === undefined ? editor.close() : editor.select(isMotion(key) ? [key] : order().slice(order().indexOf(key)).filter(next => !isMotion(next)));
  const elements = createMemo(() => GROUPS.flatMap(kinds => layout()?.elements.filter(element => (kinds as readonly string[]).includes(element.kind)).sort(byLabel) ?? []));
  const order = createMemo(() => elements().map(element => element.key));
  const device = () => devices().find(candidate => candidate.id === source());
  const player = () => { const current = device(); return current ? InputCapture.player(current) : undefined; };
  const switchTo = (change: () => void) => { editor.close(); change(); };

  let root!: HTMLDivElement, list!: HTMLDivElement;
  createTrackedEffect(() => { if (selected()) list.querySelector<HTMLElement>(".gl-binding[aria-current]")?.scrollIntoView?.({ block: "nearest" }); });
  useInputScope(() => ({ root, enabled: selected() !== undefined, overlay: true, handle: action => {
    if (action.type === "back" && action.origin === "keyboard") editor.close();
    return true;
  } }));
  createTrackedEffect(() => { const error = editor.error(); if (error) shell.fail(error); });
  useInputCapture(() => selected() ? { device: device(), control: selected(), target: root.ownerDocument, ignore: ".gl-prefs", onCapture: editor.capture, onClose: editor.close } : null);

  const pick = (event: MouseEvent) => {
    const current = art();
    if (!current) return;
    const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const x = (event.clientX - bounds.left) / bounds.width * ART_POINTS, y = (1 - (event.clientY - bounds.top) / bounds.height) * ART_POINTS;
    const nearest = Object.entries(current.positions)
      .filter(([key]) => order().includes(key))
      .map(([key, [px, py]]) => ({ key, distance: Math.hypot(px - x, py - y) }))
      .sort((a, b) => a.distance - b.distance)[0];
    if (nearest && nearest.distance < PICK_RADIUS) select(nearest.key);
  };
  const spot = () => { const key = selected(); return key ? art()?.positions[key] : undefined; };
  const prompt = () => source() === KEYBOARD ? "Press a key…" : player() === undefined ? "Not assigned" : isMotion(selected() ?? "") ? "Tilt or turn…" : "Press a button…";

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
        <div class="gl-controls-heading"><span>Gameplay Buttons</span><Show when={editor.customized()}><Button tone="bare" label="Reset" onClick={() => { editor.close(); editor.reset(); }} /></Show></div>
        <div ref={list} class="gl-controls-list">
          <For each={elements()}>{element => <button type="button" class="gl-binding" aria-current={selected() === element.key ? "true" : undefined}
            onClick={() => select(selected() === element.key ? undefined : element.key)}>
            <span class="gl-binding-label">{element.label}:</span>
            <span class="gl-binding-value">{selected() === element.key ? prompt() : describe(editor.mapping()?.bindings[element.key])}</span>
          </button>}</For>
        </div>
        <div class="gl-controls-input">
          <span>Input:</span>
          <Dropdown label="Input" glass={false} value={source()} options={[...(window.Polymer.controllers.availability.keyboardMouse === "available" ? [{ value: KEYBOARD, label: "Keyboard" }] : []), ...devices().map(device => ({ value: device.id, label: device.name }))]} onChange={id => switchTo(() => setSource(id))} />
        </div>
      </div>
    </div>
  </div>;
}
