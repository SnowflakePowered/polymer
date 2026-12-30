import { Show, createSignal } from "solid-js";
import { SaveProfiles, type Profile } from "../app/saveProfiles";
import { ChoiceStrip } from "./ChoiceStrip";
import { ActionButton, Dialog, Icon } from "./controls";

const colors = ["#c83a4b", "#276ec3", "#158555", "#b5660c", "#8541ac", "#097e86", "#b92d6a", "#705348"];

export function SaveProfileStrip(props: {
  label: string;
  platform: string;
  options: Profile[];
  value: Profile;
  onChange(profile: Profile): void;
  onCreate?(result: Awaited<ReturnType<typeof SaveProfiles.create>>): void | Promise<void>;
}) {
  const [button, setButton] = createSignal<HTMLButtonElement>();
  const [name, setName] = createSignal("");
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const open = (target: HTMLButtonElement) => {
    target.focus();
    setName("");
    setError("");
    setButton(target);
  };
  const create = async () => {
    if (busy() || !props.onCreate) return;
    const label = name().trim();
    if (!label) return setError("Enter a profile name.");
    const row = button()?.parentElement;
    setBusy(true);
    setError("");
    try {
      await props.onCreate(await SaveProfiles.create(props.platform, label, props.value?.volumes[0]));
      setButton(undefined);
      requestAnimationFrame(() => row?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus());
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  };
  const cancel = () => { if (!busy()) setButton(undefined); };
  return <>
    <ChoiceStrip label={props.label} options={props.options} value={props.value} name={item => item.name} onChange={props.onChange}
      add={props.onCreate && (SaveProfiles.supports(props.platform) || props.options.some(item => item.volumes[0]?.kind === "battery")) ? { label: "Add profile", open } : undefined}>
      {item => {
        const volume = item.volumes[0];
        const color = [...(volume?.id ?? item.name)].reduce((sum, char) => sum + char.charCodeAt(0), 0) % colors.length;
        return <span class="sk-profile-avatar" style={{ background: colors[color] }} aria-hidden="true">
          <Show when={volume?.kind !== "battery"} fallback={<Icon name="save" />}>{[...item.name][0]?.toUpperCase()}</Show>
        </span>;
      }}
    </ChoiceStrip>
    <Dialog open={!!button()} title="New save profile" onClose={cancel} buttons={<>
      <ActionButton label="Cancel" focusable onClick={cancel} />
      <ActionButton label={busy() ? "Creating…" : "Create"} tone="cyan" focusable onClick={() => void create()} />
    </>}>
      <div class="sk-name-row"><input data-autofocus aria-label="Profile name" placeholder="Profile name" value={name()} readonly={busy()}
        onInput={event => { setName(event.currentTarget.value); setError(""); }}
        onKeyDown={event => { if (event.key === "Enter") void create(); }} /></div>
      <Show when={error()}><p role="alert">{error()}</p></Show>
    </Dialog>
  </>;
}
