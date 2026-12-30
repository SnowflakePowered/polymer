import { For, Show, createEffect, createSignal } from "solid-js";
import { BatteryProfile, SaveLibrary } from "@polymer-fe/frontend/saves";
import { createResource } from "@polymer-fe/solid/state";
import { SAVE_PROFILE_PREFIX, useShell, type Prepared } from "../app/shell";
import { ActionButton, Dialog, Icon, OptionStrip, Row } from "../ui/controls";

export function SaveProfileDialog(props: { prepared?: Prepared; unavailable: boolean; suspended: boolean; onClose(): void }) {
  const shell = useShell();
  const [busy, setBusy] = createSignal(false);
  const [name, setName] = createSignal<string | null>(null);
  const [source, setSource] = createSignal("game");
  let focusTarget: HTMLButtonElement | undefined;
  const [data] = createResource(() => props.prepared, async ({ launchableId, draft }) => {
    const key = SAVE_PROFILE_PREFIX + launchableId;
    const { Storage } = window.Polymer.consolestorage;
    const [selected, volumes, saves, cards, battery] = await Promise.all([
      localStorage.getItem(key), SaveLibrary.volumes(draft.platform),
      Storage.supports("saveRepo", draft.platform), Storage.supports("memoryCard", draft.platform),
      Storage.supports("battery", draft.platform),
    ]);
    const kind = saves ? "saveRepo" as const : cards ? "memoryCard" as const : null;
    const profiles = volumes.filter(volume => volume.platform === draft.platform && volume.kind === kind);
    const options = [
      { id: "", label: profiles.length ? `Automatic (${SaveLibrary.profileName(profiles[0])})` : "Automatic" },
      ...profiles.map(volume => ({ id: volume.id, label: SaveLibrary.profileName(volume) })),
    ];
    const batteries = volumes.filter(volume => volume.kind === "battery").filter(volume => volume.platform === draft.platform);
    return { key, platform: draft.platform, kind, options, selected: selected ?? "", batteries: battery ? batteries : [] };
  });
  const battery = () => !data()?.kind || source() === "battery";
  const options = () => battery() ? data()?.batteries : data()?.options;
  const selected = () => battery() ? data()?.batteries.find(profile => profile.active)?.id : data()?.selected;
  const editable = () => !props.suspended && !!options()?.length;
  createEffect(data, () => {
    const frame = requestAnimationFrame(() => focusTarget?.focus());
    return () => cancelAnimationFrame(frame);
  });
  const close = () => { if (!busy()) props.onClose(); };
  const choose = async (id?: string) => {
    const current = data();
    if (!current || busy()) return;
    setBusy(true);
    try {
      if (battery()) {
        const profile = current.batteries.find(item => item.id === id);
        if (profile) await BatteryProfile.select(profile);
        else if (id === undefined) await BatteryProfile.create(current.platform, name() ?? "");
        else return;
      } else {
        if (id === undefined) {
          const label = name()?.trim();
          if (!label || !current.kind) return;
          id = (await SaveLibrary.create(current.kind, current.platform, label)).id;
        }
        if (id) await localStorage.setItem(current.key, id);
        else await localStorage.removeItem(current.key);
      }
      props.onClose();
    } catch (error) { shell.fail(error); } finally { setBusy(false); }
  };
  return <Dialog open title="Save profile" onClose={close} buttons={<>
    <ActionButton tone="gray" label="Cancel" focusable data-autofocus onClick={close} />
    <Show when={editable()}>
      <ActionButton tone="cyan" label="New profile" focusable onClick={() => setName("")} />
    </Show>
  </>}>
    <Show when={data()} fallback={<Row icon="save" busy={!props.unavailable && !data.error} label={data.error?.message ?? (props.unavailable ? "Game configuration unavailable." : "Loading profiles…")} />}>{current =>
      <Show when={editable()} fallback={<Row icon="save" label={props.suspended ? "Close the suspended game before switching profiles." : "This game manages saves automatically."} />}>
        <Show when={current().kind && current().batteries.length}>
          <OptionStrip label="Save type" value={source()} options={[
            { value: "game", label: current().kind === "memoryCard" ? "Memory card" : "Game saves" },
            { value: "battery", label: "Battery saves" },
          ]} onChange={setSource} />
        </Show>
        <Show when={battery()}><p>This battery profile applies to all games on this system.</p></Show>
        <Show when={!options()?.some(option => option.id === selected())}><p>The selected profile is unavailable. Choose another profile.</p></Show>
        <For each={options()}>{option =>
          <button type="button" class="ob-row" ref={row => { if (!focusTarget || selected() === option.id) focusTarget = row; }}
            aria-pressed={selected() === option.id ? "true" : "false"} onClick={() => void choose(option.id)}>
            <Icon name="save" /><span class="ob-row-text"><span>{option.label}</span></span>
            <Show when={selected() === option.id}><Icon name="check" /></Show>
          </button>
        }</For>
        <Dialog open={name() !== null} title="New save profile" onClose={() => { if (!busy()) setName(null); }} buttons={<>
          <ActionButton tone="gray" label="Cancel" focusable onClick={() => { if (!busy()) setName(null); }} />
          <Show when={name()?.trim()}><ActionButton tone="cyan" label={busy() ? "Creating…" : "Create"} focusable onClick={() => void choose()} /></Show>
        </>}>
          <input class="ob-input" type="text" aria-label="Profile name" placeholder="Profile name" data-autofocus="" value={name() ?? ""}
            onInput={event => setName(event.currentTarget.value)} onKeyDown={event => { if (event.key === "Enter") void choose(); }} />
        </Dialog>
      </Show>
    }</Show>
  </Dialog>;
}
