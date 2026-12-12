import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import type { InputSourceSelector, InputState, ManagedControllerDevice, ProjectionMode } from "@polymer-fe/frontend";
import { ActionButton, Dialog, OptionStrip, Row } from "../ui/controls";
import { MappingEditor } from "@polymer-fe/solid/mapping";

const KEYBOARD = "keyboardMouse";
const THRESHOLD = 0.6;
const IDLE_MS = 10000;
const ARM_MS = 150;

const selectorOf = (value: string): InputSourceSelector => value === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: value };

const describe = (source: string | undefined) => !source || source === "none" ? "None"
  : source.replace(/^key\.(Key|Digit)?/, "").replace(/^mouse\.button\./, "Mouse ").replace(/^button\./, "").replace(/^directional\./, "D-pad ").replace(/^analog\.stick\./, "Stick ").replaceAll(".", " ").toUpperCase();

function padSource(state: InputState, pad: { buttons: readonly string[] }) {
  const bit = pad.buttons.findIndex((_, index) => (state.buttons >>> index) & 1);
  if (bit >= 0) return pad.buttons[bit];
  const axes: readonly [readonly [number, number], string][] = [[state.leftStick, "left"], [state.rightStick, "right"]];
  for (const [[x, y], side] of axes) {
    if (Math.abs(x) > THRESHOLD) return `analog.stick.${side}.x${x > 0 ? "+" : "-"}`;
    if (Math.abs(y) > THRESHOLD) return `analog.stick.${side}.y${y > 0 ? "+" : "-"}`;
  }
  if (state.leftTrigger > THRESHOLD) return "trigger.left";
  if (state.rightTrigger > THRESHOLD) return "trigger.right";
  return undefined;
}

function Capture(props: { editor: MappingEditor; device?: ManagedControllerDevice }) {
  const controllers = window.Polymer.controllers;
  const player = () => props.device ? controllers.players.find(candidate => candidate.controller?.id === props.device!.id)?.index : undefined;
  const target = () => { const rebind = props.editor.rebind(); return rebind && rebind.keys[rebind.step]; };
  createEffect(() => {
    const key = target();
    if (!key) return;
    const armedAt = performance.now() + ARM_MS;
    const idle = setTimeout(props.editor.close, IDLE_MS);
    onCleanup(() => clearTimeout(idle));
    if (!props.device) {
      const keyboard = (event: KeyboardEvent) => {
        event.preventDefault();
        event.stopImmediatePropagation();
        if (event.repeat || performance.now() < armedAt) return;
        if (event.code === "Escape") props.editor.close();
        else void props.editor.capture(`key.${event.code}`);
      };
      const mouse = (event: MouseEvent) => {
        if ((event.target as Element | null)?.closest?.(".sk-dialog-buttons") || performance.now() < armedAt) return;
        event.preventDefault();
        event.stopImmediatePropagation();
        void props.editor.capture(`mouse.button.${event.button}`);
      };
      window.addEventListener("keydown", keyboard, true);
      window.addEventListener("mousedown", mouse, true);
      onCleanup(() => { window.removeEventListener("keydown", keyboard, true); window.removeEventListener("mousedown", mouse, true); });
      return;
    }
    let released = false;
    const poll = setInterval(() => {
      const index = player();
      const state = index === undefined ? null : window.Polymer.input.get(index);
      const source = state && padSource(state, controllers.pad);
      if (!source) released = true;
      else if (released) void props.editor.capture(source);
    }, 30);
    onCleanup(() => clearInterval(poll));
  });
  const step = () => { const rebind = props.editor.rebind(); return rebind && rebind.keys.length > 1 ? ` (${rebind.step + 1} of ${rebind.keys.length})` : ""; };
  const prompt = () => props.device
    ? player() === undefined ? `${props.device.name} is not assigned to a player. Connect it first.` : `Press a button or move a stick on ${props.device.name}.`
    : "Press a key or mouse button. Escape cancels.";
  return <Dialog open={!!target()} title={`Rebind ${props.editor.label(target() ?? "")}${step()}`} onClose={props.editor.close} onAction={() => true} buttons={<>
    <ActionButton tone="red" label="Clear" onClick={() => void props.editor.capture("none")} />
    <ActionButton tone="gray" label="Cancel" onClick={props.editor.close} />
  </>}>
    <p>{prompt()}</p>
    <p>Currently {describe(props.editor.mapping()?.bindings[target() ?? ""])}</p>
  </Dialog>;
}

export function MappingSection() {
  const controllers = window.Polymer.controllers;
  const [devices, setDevices] = createSignal<readonly ManagedControllerDevice[]>(controllers.devices);
  onMount(() => {
    const changed = () => setDevices([...controllers.devices]);
    controllers.addEventListener("statechange", changed);
    onCleanup(() => controllers.removeEventListener("statechange", changed));
  });
  const [source, setSource] = createSignal(KEYBOARD);
  const [layoutId, setLayoutId] = createSignal(controllers.layouts[0]?.id ?? "");
  const layout = createMemo(() => controllers.layouts.find(candidate => candidate.id === layoutId()));
  const device = () => devices().find(candidate => candidate.id === source());
  const editor = new MappingEditor(() => ({ kind: "source", source: selectorOf(source()) }), layout, () => source() !== KEYBOARD);
  return <>
    <OptionStrip label="Map buttons for" value={device() ? source() : KEYBOARD} options={[{ value: KEYBOARD, label: "Keyboard and mouse" }, ...devices().map(candidate => ({ value: candidate.id, label: candidate.name }))]} onChange={setSource} />
    <OptionStrip label="Layout" value={layoutId()} options={controllers.layouts.map(candidate => ({ value: candidate.id, label: candidate.name }))} onChange={setLayoutId} />
    <Show when={device() && editor.mapping()}>{mapping => <OptionStrip label="Button layout" value={mapping().mode ?? "name"}
      options={[{ value: "name", label: "Match names" }, { value: "position", label: "Match positions" }]} onChange={mode => editor.setMode(mode as ProjectionMode)} />}</Show>
    <Show when={editor.error()}>{error => <Row icon="info" label={error()} />}</Show>
    <Show when={layout() && editor.mapping()}>{mapping => <>
      <Row icon="gamepad" caption="Button mapping" label={editor.customized() ? "Customised" : "Default"}>
        <ActionButton tone="cyan" label="Configure all" focusable onClick={() => editor.select(layout()!.elements.map(element => element.key))} />
        <Show when={editor.customized()}><ActionButton tone="red" label="Reset" focusable onClick={editor.reset} /></Show>
      </Row>
      <For each={layout()!.elements}>{element => <Row caption={element.label} label={describe(mapping().bindings[element.key])}>
        <ActionButton tone="gray" label="Rebind" focusable onClick={() => editor.select([element.key])} />
      </Row>}</For>
    </>}</Show>
    <Capture editor={editor} device={device()} />
  </>;
}
