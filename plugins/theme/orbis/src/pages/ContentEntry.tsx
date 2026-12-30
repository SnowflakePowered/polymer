import { Show } from "solid-js";
import { formatBytes } from "@polymer-fe/frontend/format";
import { Icon, type IconName } from "../ui/controls";

export function ContentEntry(props: { title: string; caption: string; bytes: number; image?: string | null; icon: IconName; open(): void }) {
  return <button type="button" class="ob-row ob-content-entry" tabindex={0} onClick={props.open}>
    <Show when={props.image} fallback={<Icon name={props.icon} />}>{image => <img class="ob-row-banner" src={image()} alt="" />}</Show>
    <span class="ob-row-text"><span>{props.title}</span><small>{props.caption}</small></span>
    <span class="ob-content-size">{formatBytes(props.bytes)}</span>
  </button>;
}
