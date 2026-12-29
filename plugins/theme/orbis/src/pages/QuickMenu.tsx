import { focusTarget } from "../app/platform";
import { For, createSignal, onSettled } from "solid-js";
import { usePauseLease } from "@polymer-fe/solid/game";
import { useNavigation } from "@polymer-fe/solid/navigation";
import { useShell } from "../app/shell";
import { CloseButton, Dialog, Icon, Slider } from "../ui/controls";

function Level(props: { kind: "brightness" | "volume"; label: string }) {
  const { sys } = window.Polymer;
  const shell = useShell();
  const [value, setValue] = createSignal(sys[props.kind] ?? 0);
  const brightness = props.kind === "brightness";
  onSettled(() => {
    const event = brightness ? "systembrightnesschanged" : "systemvolumechanged";
    const refresh = () => setValue(sys[props.kind] ?? 0);
    sys.addEventListener(event, refresh);
    return () => sys.removeEventListener(event, refresh);
  });
  const change = (next: number) => {
    try {
      sys[props.kind] = brightness ? Math.max(0.01, next) : next;
      setValue(sys[props.kind] ?? next);
    } catch (error) { shell.fail(error); }
  };
  return <div class="ob-quick-row ob-level">
    <h3><Icon name={brightness ? "screen" : "volume"} />{props.label}</h3>
    <Icon name={brightness ? "sun" : "quiet"} />
    <Slider label={props.label} value={value()} onChange={change} />
    <Icon name={brightness ? "sun" : "volume"} />
  </div>;
}

export function QuickMenu() {
  const android = window.Polymer.android!;
  const navigation = useNavigation(), shell = useShell();
  const [open, setOpen] = createSignal(false);
  const [radios, setRadios] = createSignal(android.radios);
  usePauseLease(shell.pauses, () => shell.state.launch, open);
  const close = () => setOpen(false);
  onSettled(() => {
    const refresh = () => setRadios(android.radios);
    const back = (event: Event) => {
      if (open()) return close();
      if (shell.state.splash) return;
      if ((event as CustomEvent<{ held: boolean }>).detail.held) {
        refresh();
        setOpen(true);
      } else {
        navigation.dispatch({ type: "back", origin: "keyboard", sourceId: null, event: new Event("back", { cancelable: true }) });
      }
    };
    android.addEventListener("backbutton", back);
    focusTarget.addEventListener("focus", refresh);
    return () => {
      android.removeEventListener("backbutton", back);
      focusTarget.removeEventListener("focus", refresh);
    };
  });
  return <Dialog open={open()} title="Quick menu" class="ob-quick ob-system-menu" onClose={close}>
    <CloseButton onClick={close} />
    <div class="ob-quick-row ob-network">
      <h3><Icon name="globe" />Network</h3>
      <div class="ob-radios">
        <For each={["wifi", "bluetooth"] as const}>{key =>
          <button type="button" data-autofocus={key === "wifi" || undefined} aria-pressed={radios()[key] ? "true" : "false"}
            onClick={() => void android.openRadioSettings(key).catch(shell.fail)}>
            <Icon name={key} /><span><i />{key === "wifi" ? "Wi-Fi" : "Bluetooth"}</span>
          </button>
        }</For>
      </div>
    </div>
    <Level kind="brightness" label="Brightness" />
    <Level kind="volume" label="Volume" />
  </Dialog>;
}
