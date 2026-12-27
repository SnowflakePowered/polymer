import type { ParentProps } from "solid-js";
import type { PauseRelease } from "@polymer-fe/frontend/pause";
import { usePauseLease } from "@polymer-fe/solid/game";
import { useShell } from "../../app/shell-context";

export function PauseDecorator(props: ParentProps<{
  releaseRef?: (release: PauseRelease) => void;
}>) {
  const shell = useShell();
  usePauseLease(shell.pauses, () => shell.model.launch, () => true, release => {
    if (release) props.releaseRef?.(release);
  });
  return <>{props.children}</>;
}
