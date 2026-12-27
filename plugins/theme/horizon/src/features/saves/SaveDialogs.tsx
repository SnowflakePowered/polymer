import { createEffect, createSignal } from "solid-js";
import { Button, Dialog, TextField } from "../../ui";

export type NameRequest = { title: string; label: string; confirm: string; submit(label: string): Promise<unknown> };

export function ProfileNameDialog(props: { request: NameRequest | null; pending: boolean; returnFocus(): HTMLElement | null; onClose(): void }) {
  const [label, setLabel] = createSignal("");
  createEffect(() => setLabel(props.request?.label ?? ""));
  const submit = async () => {
    if (!label().trim()) return;
    await props.request!.submit(label().trim());
    props.onClose();
  };
  return <Dialog open={!!props.request} pending={props.pending} returnFocus={props.returnFocus} title={props.request?.title ?? ""} onOpenChange={open => { if (!open) props.onClose(); }}
    actions={<><Button disabled={props.pending} onClick={props.onClose}>Cancel</Button><Button appearance="primary" pending={props.pending} disabled={!label().trim()} onClick={() => void submit()}>{props.request?.confirm}</Button></>}>
    <form onSubmit={event => { event.preventDefault(); void submit(); }}><TextField label="Profile name" value={label()} onValueChange={setLabel} /></form>
  </Dialog>;
}
