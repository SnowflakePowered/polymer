import { Show, createEffect, onCleanup } from "solid-js";
import type { ManagedControllerDevice } from "@polymer-fe/frontend";
import { InputCapture, capturePrompt } from "@polymer-fe/frontend/mapping";
import { Button, Modal } from "../../../ui";
import { keyGlyph } from "@polymer-fe/controller-assets/keys";
import type { PadFamily } from "@polymer-fe/controller-assets/pads";
import { SourceChip } from "./SourceChip";

export function BindCapture(props: { open: boolean; target: string; label: string; glyph?: string; current: string; family: PadFamily; device?: ManagedControllerDevice; onCapture(source: string): void; onClose(): void }) {
  const player = () => props.device ? InputCapture.player(props.device) : undefined;

  createEffect(() => {
    props.target;
    if (!props.open) return;
    onCleanup(new InputCapture({ device: props.device, control: props.target, ignore: ".vp-modal-buttons", onCapture: props.onCapture, onClose: props.onClose }).dispose);
  });

  const description = () => props.device
    ? player() === undefined ? `${props.device.name} is not assigned to a player. Connect it first.` : `${capturePrompt(props.target, props.device.name)}.`
    : "Press a key or mouse button.";

  return <Modal open={props.open} onClose={props.onClose} title={<>Rebind <Show when={props.glyph}>{src => <img class="vp-glyph vp-capture-target" src={src()} alt="" />}</Show> {props.label}</>} description={description()}
    onAction={() => true}
    buttons={<><Button onClick={() => props.onCapture("none")}>Clear</Button><Button data-autofocus onClick={props.onClose}>Cancel</Button></>}>
    <p class="vp-capture-current">Currently <span class="vp-callout vp-capture-chip"><SourceChip family={props.family} sources={[props.current]} /></span></p>
    <Show when={!props.device}><p class="vp-capture-cancel">Press <img class="vp-glyph" src={keyGlyph("key.Escape")} alt="Esc" /> to cancel.</p></Show>
  </Modal>;
}
