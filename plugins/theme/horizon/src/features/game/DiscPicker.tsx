import { createSignal } from "solid-js";
import { errorMessage } from "@polymer-fe/frontend/format";
import { useDiscSwitcher } from "@polymer-fe/solid/game";
import type { LaunchInstance } from "@polymer-fe/frontend";
import { ActionDialog, ActionRow, Icon } from "../../ui";

export function DiscPicker(props: { launch: LaunchInstance }) {
  const [choosing, setChoosing] = createSignal(false);
  const [error, setError] = createSignal("");
  const disc = useDiscSwitcher(() => props.launch, reason => setError(errorMessage(reason)));
  let row!: HTMLButtonElement;
  return <>
    <ActionRow ref={row} disabled={!props.launch.canChangeDisc} pending={disc.changing()} description={error() || `Playing disc ${disc.current() + 1} of ${disc.discs().length}`} onClick={() => setChoosing(true)}>
      <Icon name="disc" tone="action" /> Change disc
    </ActionRow>
    <ActionDialog open={choosing()} title="Change disc" returnFocus={() => row} onClose={() => setChoosing(false)} actions={disc.discs().map((item, index) => ({
      label: `Disc ${index + 1}`,
      description: index === disc.current() ? "Currently playing" : item.serial ?? undefined,
      disabled: index === disc.current(),
      run: () => { setError(""); disc.change(index); },
    }))} />
  </>;
}
