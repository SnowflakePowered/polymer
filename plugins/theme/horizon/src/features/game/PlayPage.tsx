import { useInputScope, useNavigation } from "../../ui";
import { useShell } from "../../app/shell-context";
import { PauseOverlay } from "./PauseOverlay";
export function PlayPage() {
  const shell = useShell();
  const navigation = useNavigation();
  useInputScope(() => ({ root: document.body, handle: action => {
    if (shell.model.launcher.kind === "closing") return false;
    if (action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) {
      navigation.sounds.played = true;
      return false;
    }
    shell.setModel(state => { state.pauseOpen = !state.pauseOpen; });
    return true;
  } }));
  return <PauseOverlay />;
}
