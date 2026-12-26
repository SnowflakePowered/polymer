import { For, Show, createEffect, createMemo, createSignal, onCleanup } from "solid-js";
import { useControllerDevices } from "@polymer-fe/solid/settings";
import type { InputSourceSelector, ManagedControllerDevice, ProjectionMode } from "@polymer-fe/frontend";
import { InputCapture, capturePrompt, isMotion, sourceLabel } from "@polymer-fe/frontend/mapping";
import { ActionButton, Dialog, OptionStrip, Row } from "../ui/controls";
import { MappingEditor } from "@polymer-fe/solid/mapping";

const KEYBOARD = "keyboardMouse";

const selectorOf = (value: string): InputSourceSelector => value === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: value };

const describe = (source: string | undefined) => !source || source === "none" ? "None"
  : isMotion(source) ? sourceLabel(source).toUpperCase() : source.replace(/^key\.(Key|Digit)?/, "").replace(/^mouse\.button\./, "Mouse ").replace(/^button\./, "").replace(/^directional\./, "D-pad ").replace(/^analog\.stick\./, "Stick ").replaceAll(".", " ").toUpperCase();

function Capture(props: { editor: MappingEditor; device?: ManagedControllerDevice }) {
  const player = () => props.device ? InputCapture.player(props.device) : undefined;
  const target = () => { const rebind = props.editor.rebind(); return rebind && rebind.keys[rebind.step]; };
  createEffect(() => {
    if (!target()) return;
    onCleanup(new InputCapture({ device: props.device, control: target(), ignore: ".sk-dialog-buttons", onCapture: source => void props.editor.capture(source), onClose: props.editor.close }).dispose);
  });
  const step = () => { const rebind = props.editor.rebind(); return rebind && rebind.keys.length > 1 ? ` (${rebind.step + 1} of ${rebind.keys.length})` : ""; };
  const prompt = () => props.device
    ? player() === undefined ? `${props.device.name} is not assigned to a player. Connect it first.` : `${capturePrompt(target() ?? "", props.device.name)}.`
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
  const devices = useControllerDevices();
  const [source, setSource] = createSignal(window.Polymer.controllers.availability.keyboardMouse === "available" ? KEYBOARD : window.Polymer.controllers.devices[0]?.id ?? KEYBOARD);
  const [layoutId, setLayoutId] = createSignal(controllers.layouts[0]?.id ?? "");
  const layout = createMemo(() => controllers.layouts.find(candidate => candidate.id === layoutId()));
  const device = () => devices().find(candidate => candidate.id === source());
  const editor = new MappingEditor(() => ({ kind: "source", source: selectorOf(source()) }), layout, () => source() !== KEYBOARD);
  return <>
    <OptionStrip label="Map buttons for" value={device() ? source() : KEYBOARD} options={[...(window.Polymer.controllers.availability.keyboardMouse === "available" ? [{ value: KEYBOARD, label: "Keyboard and mouse" }] : []), ...devices().map(candidate => ({ value: candidate.id, label: candidate.name }))]} onChange={setSource} />
    <OptionStrip label="Layout" value={layoutId()} options={controllers.layouts.map(candidate => ({ value: candidate.id, label: candidate.name }))} onChange={setLayoutId} />
    <Show when={device() && editor.mapping()}>{mapping => <OptionStrip label="Button layout" value={mapping().mode ?? "name"}
      options={[{ value: "name", label: "Match names" }, { value: "position", label: "Match positions" }]} onChange={mode => editor.setMode(mode as ProjectionMode)} />}</Show>
    <Show when={editor.error()}>{error => <Row icon="info" label={error()} />}</Show>
    <Show when={layout() && editor.mapping()}>{mapping => <>
      <Row icon="gamepad" caption="Button mapping" label={editor.customized() ? "Customised" : "Default"}>
        <ActionButton tone="cyan" label="Configure all" focusable onClick={() => editor.select(layout()!.elements.map(element => element.key).filter(key => !isMotion(key)))} />
        <Show when={editor.customized()}><ActionButton tone="red" label="Reset" focusable onClick={editor.reset} /></Show>
      </Row>
      <For each={layout()!.elements}>{element => <Row caption={element.label} label={describe(mapping().bindings[element.key])}>
        <ActionButton tone="gray" label="Rebind" focusable onClick={() => editor.select([element.key])} />
      </Row>}</For>
    </>}</Show>
    <Capture editor={editor} device={device()} />
  </>;
}
