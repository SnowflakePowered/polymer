import { For, Show, createEffect, createMemo, onCleanup } from "solid-js";
import { useControllerDevices } from "@polymer-fe/solid/settings";
import type { InputLayout, InputSourceSelector, ManagedControllerDevice, ProjectionMode } from "@polymer-fe/frontend";
import { InputCapture, capturePrompt, isMotion } from "@polymer-fe/frontend/mapping";
import { padFamily, padGlyph } from "@polymer-fe/controller-assets/pads";
import { targetGlyph } from "@polymer-fe/controller-assets/targets";
import { ActionButton, Arrow, Dialog, LinkRow, OptionStrip, Row } from "../ui/controls";
import type { DetailProps } from "../ui/stack";
import { AssignmentPicture, Assigned, describe } from "./AssignmentPicture";
import { MappingEditor } from "@polymer-fe/solid/mapping";

export const KEYBOARD = "keyboardMouse";

const selectorOf = (value: string): InputSourceSelector => value === KEYBOARD ? { kind: "keyboardMouse" } : { kind: "device", deviceId: value };

function Capture(props: { editor: MappingEditor; device?: ManagedControllerDevice }) {
  const player = () => props.device ? InputCapture.player(props.device) : undefined;
  const target = () => { const rebind = props.editor.rebind(); return rebind && rebind.keys[rebind.step]; };
  createEffect(() => {
    if (!target()) return;
    onCleanup(new InputCapture({ device: props.device, control: target(), ignore: ".ob-dialog-buttons", onCapture: source => void props.editor.capture(source), onClose: props.editor.close }).dispose);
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

/** The page of one input source: every layout it can be mapped to, each opening a page of its own. */
export function SourcePage(props: DetailProps & { source: string }) {
  return <For each={window.Polymer.controllers.layouts}>{layout => <LinkRow icon="gamepad" label={layout.name}
    onClick={() => props.onOpen({ id: layout.id, title: layout.name, content: pages => <LayoutPage {...pages} source={props.source} layout={layout.id} /> })} />}</For>;
}

/** How the buttons of a layout are assigned on one input source. */
function LayoutPage(props: DetailProps & { source: string; layout: string }) {
  const devices = useControllerDevices();
  const layout = createMemo(() => window.Polymer.controllers.layouts.find(candidate => candidate.id === props.layout));
  const device = () => devices().find(candidate => candidate.id === props.source);
  const editor = new MappingEditor(() => ({ kind: "source", source: selectorOf(props.source) }), layout, () => props.source !== KEYBOARD);
  const customize = () => props.onOpen({ id: "customize", title: "Customize Button Assignments", barred: true, content: pages => <CustomizePage {...pages} editor={editor} layout={layout()!} device={device()} /> });
  return <Show when={props.source === KEYBOARD || device()} fallback={<Row icon="gamepad" label="This controller is no longer available." />}>
    <Show when={device() && editor.mapping()}>{mapping => <OptionStrip label="Button layout" value={mapping().mode ?? "name"}
      options={[{ value: "name", label: "Match names" }, { value: "position", label: "Match positions" }]} onChange={mode => editor.setMode(mode as ProjectionMode)} />}</Show>
    <Show when={editor.error()}>{error => <Row icon="info" label={error()} />}</Show>
    <Show when={layout() && editor.mapping()}>{mapping => <>
      <LinkRow icon="gamepad" label="Customize Button Assignments" value={editor.customized() ? "Customized" : "Default"} onClick={customize} />
      <AssignmentPicture layout={layout()!} family={padFamily(device())} bindings={mapping().bindings} />
    </>}</Show>
  </Show>;
}

/** Every button of a layout with what it is assigned to. Leaving it any way but with Confirm puts the assignments back. */
function CustomizePage(props: DetailProps & { editor: MappingEditor; layout: InputLayout; device?: ManagedControllerDevice }) {
  const before = props.editor.mapping()!;
  props.onLeave(() => { if (props.editor.mapping() !== before) props.editor.restore(before); });
  const mark = (key: string) => targetGlyph(props.layout.id, key) ?? (/^(directional|analog)\./.test(key) ? padGlyph(padFamily({ name: props.layout.name, vendorId: null }), key) : undefined);
  const confirm = () => { props.onLeave(() => {}); props.onClose(); };
  return <>
    <For each={props.layout.elements}>{element => <button type="button" class="ob-row ob-settings-entry" onClick={() => props.editor.select([element.key])}>
      <span class="ob-target"><Show when={mark(element.key)}>{image => <img src={image()} alt="" />}</Show></span><span class="ob-row-text">{element.label}</span>
      <Assigned family={padFamily(props.device)} sources={[props.editor.mapping()?.bindings[element.key]]} /><Arrow />
    </button>}</For>
    <props.Bar><div class="ob-bar-buttons">
      <ActionButton label="Cancel" focusable onClick={props.onClose} />
      <ActionButton label="Reset" focusable onClick={props.editor.reset} />
      <ActionButton label="Set All" focusable onClick={() => props.editor.select(props.layout.elements.map(element => element.key).filter(key => !isMotion(key)))} />
      <ActionButton label="Confirm" focusable onClick={confirm} />
    </div></props.Bar>
    <Capture editor={props.editor} device={props.device} />
  </>;
}
