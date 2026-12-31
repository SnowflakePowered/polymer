import { For, Show, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { errorMessage } from "@polymer-fe/frontend/format";
import { ErrorState, ScrollingText, Spinner } from "../../ui";
import { ProfileAvatar, SaveProfile } from "../saves/ProfilePicker";
import { ProfileNameDialog } from "../saves/SaveDialogs";
import type { GameSaveProfiles } from "./game-save-profiles";
import "./SaveProfileSection.css";

export function SaveProfileSection(props: { source: GameSaveProfiles }) {
  const [data, { refetch, mutate }] = createResource(() => props.source, source => source.load());
  const volumes = createMemo(() => data()?.profiles ?? []);
  const profiles = createMemo(() => volumes().length ? SaveProfile.list(volumes()) : [new SaveProfile("Default")]);
  const [adding, setAdding] = createSignal(false);
  const [pending, setPending] = createSignal(false);
  const [error, setError] = createSignal("");
  const [focused, setFocused] = createSignal<SaveProfile>();
  let grid!: HTMLDivElement;
  const selectedCard = () => grid.querySelector<HTMLButtonElement>("[data-input-default]");

  const select = async (id?: string) => {
    if (pending() || id === data()?.selected) return;
    setPending(true);
    setError("");
    try {
      await props.source.select(id);
      mutate(current => current && { ...current, selected: id });
    } catch (reason) { setError(errorMessage(reason)); }
    finally { setPending(false); }
  };
  const create = async (label: string) => {
    if (pending() || !data()) return;
    setPending(true);
    setError("");
    try {
      await props.source.create(label, volumes());
      await refetch();
      requestAnimationFrame(() => selectedCard()?.focus());
    } catch (reason) { setError(errorMessage(reason)); }
    finally { setPending(false); }
  };

  return <>
    <Show when={data.error || error()}><ErrorState message={error() || String(data.error)} /></Show>
    <Show when={data()} fallback={<Show when={data.loading}><Spinner label="Loading save profiles" /></Show>}>
      <Show when={data()?.selected && !volumes().some(volume => volume.id === data()?.selected)}>
        <ErrorState message="Save profile unavailable. Choose another profile for this game." />
      </Show>
      <div class="horizon-game-profiles" ref={grid} data-nav-group role="group" aria-label="Save profiles">
        <For each={profiles()}>{profile => {
          const id = profile.volumes[0]?.id;
          const selected = () => id === data()?.selected;
          return <button type="button" data-select-ring="outer" data-input-default={selected() ? "" : undefined}
            aria-label={profile.name} aria-pressed={selected() ? "true" : "false"} onClick={() => void select(id)}
            onFocus={() => setFocused(profile)} onBlur={() => setFocused(undefined)}>
            <span class="horizon-game-portrait"><ProfileAvatar profile={profile} /></span>
            <ScrollingText active={focused() === profile}>{profile.name}</ScrollingText>
            <Show when={selected()}><svg class="horizon-profile-check" viewBox="0 0 24 24" aria-hidden="true">
              <path d="M5 12l5 5 9-10" fill="none" stroke="currentColor" stroke-width="3" />
            </svg></Show>
          </button>;
        }}</For>
        <button type="button" class="horizon-game-profile-add" data-select-ring="outer" onClick={() => setAdding(true)}>
          <span class="horizon-game-portrait" aria-hidden="true">+</span>
          <span>Add profile</span>
        </button>
      </div>
    </Show>
    <Show when={adding()}>
      <ProfileNameDialog request={{ title: "New profile", label: "", confirm: "Create", submit: create }} pending={pending()}
        returnFocus={selectedCard} onClose={() => setAdding(false)} />
    </Show>
  </>;
}
