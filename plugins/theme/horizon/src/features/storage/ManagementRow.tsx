import { Show, createSignal, type ParentProps } from "solid-js";
import { BannerImage, Icon, ScrollingText, type IconName } from "../../ui";
import "./StoragePage.css";

export function ManagementIcon(props: { src?: string | null; fallback: IconName }) {
  return <Show when={props.src} fallback={<span class="horizon-entry-icon"><Icon name={props.fallback} tone="muted" /></span>}>
    {src => <BannerImage class="horizon-entry-icon" src={src()} />}
  </Show>;
}

export function ManagementRow(props: ParentProps<{
  id: string; title: string; description: string; icon?: string | null; fallback: IconName;
  onOpen(): void;
}>) {
  const [focused, setFocused] = createSignal(false);
  return <button type="button" class="horizon-entry" data-select-ring data-entry={props.id}
    onFocus={() => setFocused(true)} onBlur={() => setFocused(false)} onClick={props.onOpen}>
    <ManagementIcon src={props.icon} fallback={props.fallback} />
    <span><ScrollingText active={focused()}>{props.title}</ScrollingText><small>{props.description}</small>{props.children}</span>
  </button>;
}
