import { For, Show, createEffect, createMemo, onCleanup } from "solid-js";
import { useControllerDevices } from "@polymer-fe/solid/settings";
import type { InputSourceSelector, ManagedControllerDevice, ProjectionMode } from "@polymer-fe/frontend";
import { InputCapture } from "@polymer-fe/frontend/mapping";
import { ActionButton, Dialog, LinkRow, OptionStrip, Row, type DetailProps } from "../ui/controls";
import { MappingEditor } from "@polymer-fe/solid/mapping";

export const KEYBOARD = "keyboardMouse";

const selectorOf = (value: string): InputSourceSelector => value === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: value };

const describe = (source: string | undefined) => !source || source === "none" ? "None"
  : source.replace(/^key\.(Key|Digit)?/, "").replace(/^mouse\.button\./, "Mouse ").replace(/^button\./, "").replace(/^directional\./, "D-pad ").replace(/^analog\.stick\./, "Stick ").replaceAll(".", " ").toUpperCase();

function Capture(props: { editor: MappingEditor; device?: ManagedControllerDevice }) {
  const player = () => props.device ? InputCapture.player(props.device) : undefined;
  const target = () => { const rebind = props.editor.rebind(); return rebind && rebind.keys[rebind.step]; };
  createEffect(() => {
    if (!target()) return;
    onCleanup(new InputCapture({ device: props.device, ignore: ".ob-dialog-buttons", onCapture: source => void props.editor.capture(source), onClose: props.editor.close }).dispose);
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

/** The page of one input source: every layout it can be mapped to, each opening a page of its own. */
export function SourcePage(props: DetailProps & { source: string }) {
  return <For each={window.Polymer.controllers.layouts}>{layout => <LinkRow icon="gamepad" label={layout.name} autofocus={layout.id === props.last}
    onClick={() => props.onOpen({ id: layout.id, title: layout.name, content: () => <LayoutPage source={props.source} layout={layout.id} /> })} />}</For>;
}

/** What each button of a layout does on one input source. */
function LayoutPage(props: { source: string; layout: string }) {
  const devices = useControllerDevices();
  const layout = createMemo(() => window.Polymer.controllers.layouts.find(candidate => candidate.id === props.layout));
  const device = () => devices().find(candidate => candidate.id === props.source);
  const editor = new MappingEditor(() => ({ kind: "source", source: selectorOf(props.source) }), layout, () => props.source !== KEYBOARD);
  return <Show when={props.source === KEYBOARD || device()} fallback={<Row icon="gamepad" label="This controller is no longer available." />}>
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
  </Show>;
}
