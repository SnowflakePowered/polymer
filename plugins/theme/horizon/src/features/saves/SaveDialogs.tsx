import { Show, createTrackedEffect, createSignal } from "solid-js";
import { Button, Dialog, Select, TextField } from "../../ui";

export type NameRequest = { title: string; label: string; confirm: string; platforms?: { value: string; label: string }[]; submit(label: string, platform: string): Promise<unknown> };

export function ProfileNameDialog(props: { request: NameRequest | null; pending: boolean; returnFocus(): HTMLElement | null; onClose(): void }) {
  const [label, setLabel] = createSignal("");
  const [platform, setPlatform] = createSignal("");
  createTrackedEffect(() => {
    setLabel(props.request?.label ?? "");
    setPlatform(props.request?.platforms?.[0]?.value ?? "");
  });
  const submit = async () => {
    if (!label().trim()) return;
    await props.request!.submit(label().trim(), platform());
    props.onClose();
  };
  return <Dialog open={!!props.request} pending={props.pending} returnFocus={props.returnFocus} title={props.request?.title ?? ""} onOpenChange={open => { if (!open) props.onClose(); }}
    actions={<><Button disabled={props.pending} onClick={props.onClose}>Cancel</Button><Button appearance="primary" pending={props.pending} disabled={!label().trim()} onClick={() => void submit()}>{props.request?.confirm}</Button></>}>
    <form class="horizon-profile-form" onSubmit={event => { event.preventDefault(); void submit(); }}>
      <TextField label="Profile name" value={label()} onValueChange={setLabel} />
      <Show when={props.request?.platforms}>{items => <Select label="Platform" value={platform()} items={items()} onValueChange={value => { if (value) setPlatform(value); }} />}</Show>
    </form>
  </Dialog>;
}
