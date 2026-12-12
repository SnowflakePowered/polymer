import { onCleanup } from "solid-js";
import { NavigationController as BaseNavigationController, useNavigation as useBaseNavigation, type InputAction } from "@polymer-fe/solid/navigation";
import { SoundBoard } from "./sounds";
export * from "@polymer-fe/solid/navigation";

export class NavigationController extends BaseNavigationController {
  readonly sounds = new SoundBoard();

  override dispatch(action: InputAction) {
    const editing = action.origin === "keyboard" && !!document.activeElement?.closest("input:not([type='checkbox']), textarea, [contenteditable='true']");
    this.sounds.played = editing || action.event.defaultPrevented;
    const routed = super.dispatch(action);
    this.sounds.routed(action.type, action.event.defaultPrevented);
    return routed;
  }

  override attach(target: Document) {
    super.attach(target);
    onCleanup(this.sounds.mount(target.body));
  }
}

export const useNavigation = () => useBaseNavigation<NavigationController>();
