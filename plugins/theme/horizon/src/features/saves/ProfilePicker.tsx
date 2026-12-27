import { For, Show } from "solid-js";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import "./ProfilePicker.css";

const colors = ["#c83a4b", "#276ec3", "#158555", "#b5660c", "#8541ac", "#097e86", "#b92d6a", "#705348"];
export const profileName = (volume: ConsoleStorageVolume) => volume.kind === "battery" ? "Battery saves" : volume.label || "Default";

export function ProfileAvatar(props: { volume: ConsoleStorageVolume }) {
  const color = () => [...props.volume.id].reduce((sum, char) => sum + char.charCodeAt(0), 0) % colors.length;
  return <span class="horizon-profile-icon" style={{ "background-color": colors[color()] }}>{profileName(props.volume).trim().charAt(0).toUpperCase()}</span>;
}

export function ProfilePicker(props: {
  profiles: ConsoleStorageVolume[]; canAdd: boolean; onFocus(id: string): void; onSelect(id: string): void; onAdd(): void;
}) {
  return <div class="horizon-profile-picker">
    <h2>Which profile do you want to use?</h2>
    <div class="horizon-profile-list" role="group" aria-label="Profiles" data-nav-group>
      <For each={props.profiles}>{volume => <button type="button" data-select-ring="outer" data-profile={volume.id}
        onFocus={() => props.onFocus(volume.id)} onClick={() => props.onSelect(volume.id)}>
        <ProfileAvatar volume={volume} /><span class="horizon-profile-name">{profileName(volume)}</span>
      </button>}</For>
      <Show when={props.canAdd}><button type="button" class="horizon-add-profile" aria-label="Add profile" data-select-ring="outer" onFocus={() => props.onFocus("")} onClick={props.onAdd}>
        <span aria-hidden="true">+</span><span class="horizon-profile-name">Add profile</span>
      </button></Show>
    </div>
  </div>;
}
