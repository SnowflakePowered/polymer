import { Show, createEffect, onCleanup } from "solid-js";
import type { ManagedControllerDevice } from "@polymer-fe/frontend";
import { InputCapture, capturePrompt } from "@polymer-fe/frontend/mapping";
import { Button, Dialog } from "../../ui";
import { keyGlyph } from "@polymer-fe/controller-assets/keys";
import type { PadFamily } from "@polymer-fe/controller-assets/pads";
import { SourceChip } from "./SourceChip";

export function BindCapture(props: { open: boolean; target: string; label: string; glyph?: string; current: string; family: PadFamily; device?: ManagedControllerDevice; onCapture(source: string): void; onClose(): void }) {
  const player = () => props.device ? InputCapture.player(props.device) : undefined;

  createEffect(() => {
    props.target;
    if (!props.open) return;
    onCleanup(new InputCapture({ device: props.device, control: props.target, ignore: ".hz-actions", onCapture: props.onCapture, onClose: props.onClose }).dispose);
  });

  const description = () => props.device
    ? player() === undefined ? `${props.device.name} is not assigned to a player. Connect it first.` : `${capturePrompt(props.target, props.device.name)}.`
    : "Press a key or mouse button.";

  return <Dialog open={props.open} onOpenChange={open => { if (!open) props.onClose(); }} title={<>Rebind <Show when={props.glyph}>{src => <img class="hz-button-glyph horizon-capture-target" src={src()} alt="" />}</Show> {props.label}</>} description={description()}
    onAction={() => true}
    actions={<><Button onClick={() => props.onCapture("none")}>Clear</Button><Button onClick={props.onClose}>Cancel</Button></>}>
    <p class="horizon-capture-current">Currently <span class="horizon-callout horizon-capture-chip"><SourceChip family={props.family} sources={[props.current]} /></span></p>
    <Show when={!props.device}><p class="horizon-capture-cancel">Press <img class="hz-button-glyph" src={keyGlyph("key.Escape")} alt="Esc" /> to cancel.</p></Show>
  </Dialog>;
}
