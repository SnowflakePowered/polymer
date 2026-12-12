import { NavigationController as BaseNavigationController, useNavigation as useBaseNavigation, type InputAction } from "@polymer-fe/solid/navigation";
import { SoundBoard, type SoundName } from "./sounds";
export * from "@polymer-fe/solid/navigation";

export class NavigationController extends BaseNavigationController {
  readonly sounds = new SoundBoard();
  quiet = false;

  override dispatch(action: InputAction) {
    const handled = super.dispatch(action);
    const sound: SoundName | null = action.type === "move" ? handled ? "move" : "blocked" : !handled ? null : action.type === "activate" ? "select" : action.type === "back" ? "back" : null;
    if (sound && !this.quiet) this.sounds.play(sound);
    return handled;
  }
}

export const useNavigation = () => useBaseNavigation<NavigationController>();
