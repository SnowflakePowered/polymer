import { Show } from "solid-js";
import type { Profile } from "../app/saveProfiles";
import { ChoiceStrip } from "./ChoiceStrip";
import { Icon } from "./controls";

const colors = ["#c83a4b", "#276ec3", "#158555", "#b5660c", "#8541ac", "#097e86", "#b92d6a", "#705348"];

export function SaveProfileStrip(props: {
  label: string;
  options: Profile[];
  value: Profile;
  onChange(profile: Profile): void;
}) {
  return <ChoiceStrip label={props.label} options={props.options} value={props.value} name={item => item.name} onChange={props.onChange}>
    {item => {
      const volume = item.volumes[0];
      const color = [...(volume?.id ?? item.name)].reduce((sum, char) => sum + char.charCodeAt(0), 0) % colors.length;
      return <span class="sk-profile-avatar" style={{ background: colors[color] }} aria-hidden="true">
        <Show when={volume?.kind !== "battery"} fallback={<Icon name="save" />}>{[...item.name][0]?.toUpperCase()}</Show>
      </span>;
    }}
  </ChoiceStrip>;
}
