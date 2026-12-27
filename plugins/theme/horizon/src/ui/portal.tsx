import { type ParentProps } from "solid-js";
import { Portal } from "@solidjs/web";
export function OverlayPortal(props: ParentProps) {
  return <Portal>{props.children}</Portal>;
}
