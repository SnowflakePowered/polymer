import { For, Show, createEffect, createSignal, untrack } from "solid-js";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { platformName } from "@polymer-fe/frontend/platform";
import { SaveLibrary } from "@polymer-fe/frontend/saves";
import { ActionHints, Button, DialogParts, OverlayPortal, Spinner, useNavigation } from "../../ui";
import "./ProfilePicker.css";

const colors = ["#c83a4b", "#276ec3", "#158555", "#b5660c", "#8541ac", "#097e86", "#b92d6a", "#705348"];
export const profileName = (volume: ConsoleStorageVolume) => SaveLibrary.profileName(volume);

export class SaveProfile {
  readonly volumes: ConsoleStorageVolume[] = [];

  constructor(readonly name: string) {}

  static list(volumes: ConsoleStorageVolume[]) {
    const profiles: SaveProfile[] = [];
    const named = new Map<string, SaveProfile>();
    for (const volume of volumes) {
      const name = profileName(volume);
      const battery = volume.kind === "battery";
      const key = battery ? "" : name;
      let profile = named.get(key);
      if (!profile) {
        profile = new SaveProfile(name);
        named.set(key, profile);
        profiles.push(profile);
      } else if (!battery && profile.volumes.some(item => item.platform === volume.platform)) {
        profile = new SaveProfile(`${name} · ${platformName(volume.platform)}`);
        profiles.push(profile);
      }
      profile.volumes.push(volume);
    }
    return profiles;
  }
}

export function ProfileAvatar(props: { profile: SaveProfile }) {
  const color = () => [...props.profile.volumes[0].id].reduce((sum, char) => sum + char.charCodeAt(0), 0) % colors.length;
  return <span class="horizon-profile-icon" style={{ "background-color": colors[color()] }}>{props.profile.name.charAt(0).toUpperCase()}</span>;
}

export function ProfilePicker(props: {
  profiles: SaveProfile[]; selected?: SaveProfile; loading: boolean; canAdd: boolean; error: string;
  onSelect(profile: SaveProfile): void; onOptions(profile: SaveProfile): void; onAdd(): void; onBack(): void;
}) {
  const navigation = useNavigation();
  const [focused, setFocused] = createSignal<SaveProfile | null>(untrack(() => props.selected ?? null));
  let list!: HTMLDivElement;
  const initial = () => list?.querySelector<HTMLButtonElement>("[data-input-default]") ?? null;
  createEffect(() => props.loading ? undefined : props.selected ?? null, profile => {
    if (profile === undefined) return;
    setFocused(profile);
    queueMicrotask(() => initial()?.focus());
  }, { defer: true });
  const options = () => focused()?.volumes[0].kind !== "battery" && focused();
  const hints = () => [
    ...props.canAdd && navigation.origin() === "controller" ? [{ action: "confirm" as const, label: "Add profile" }] : [],
    ...options() ? [{ action: "details" as const, label: "Options" }] : [],
    { action: "back" as const, label: "Back" }, { action: "activate" as const, label: "OK" },
  ];
  return <DialogParts.Root open initialFocusEl={initial} finalFocusEl={false} onOpenChange={event => { if (!event.open) props.onBack(); }}>
    <OverlayPortal>
      <DialogParts.Positioner class="hz-dialog-positioner horizon-profile-positioner">
        <DialogParts.Backdrop class="horizon-profile-backdrop" />
        <DialogParts.Content class="horizon-profile-picker" hints={hints} onAction={action => {
          if (action.type === "confirm" && props.canAdd) { props.onAdd(); return true; }
          const profile = options();
          if (action.type === "details" && profile) { props.onOptions(profile); return true; }
          if (action.type !== "move" || !action.direction) return false;
          if (!navigation.move(list, action.direction)) navigation.bump(action.direction);
          return true;
        }}>
          <DialogParts.Title>Which profile do you want to use?</DialogParts.Title>
          <Show when={props.error}><p role="alert">{props.error}</p></Show>
          <div ref={list} class="horizon-profile-list">
            <Show when={!props.profiles.length}>
              <Show when={!props.loading} fallback={<Spinner label="Loading profiles" />}>
                <Show when={!props.error}><p>No profiles yet. Play a game to create save data.</p></Show>
                <Button data-input-default onClick={props.onBack}>Back</Button>
              </Show>
            </Show>
            <For each={props.profiles}>{profile => <button type="button" data-profile={profile.volumes[0].id}
              data-input-default={profile === props.selected ? "" : undefined} title={profile.name}
              onFocus={() => setFocused(profile)} onClick={() => props.onSelect(profile)}>
              <span data-select-ring="outer"><ProfileAvatar profile={profile} /></span>
              <span class="horizon-profile-name">{profile.name}</span>
            </button>}</For>
            <Show when={props.canAdd}><button type="button" class="horizon-add-profile" aria-label="Add profile" onFocus={() => setFocused(null)} onClick={props.onAdd}>
              <span data-select-ring="outer">+</span><span class="horizon-profile-name">Add profile</span>
            </button></Show>
          </div>
          <ActionHints />
        </DialogParts.Content>
      </DialogParts.Positioner>
    </OverlayPortal>
  </DialogParts.Root>;
}
