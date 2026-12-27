import { onCleanup } from "solid-js";
import { NavigationController as BaseNavigationController, useNavigation as useBaseNavigation, type Direction, type InputAction } from "@polymer-fe/solid/navigation";
import { SoundBoard } from "./sounds";
export * from "@polymer-fe/solid/navigation";

export class NavigationController extends BaseNavigationController {
  readonly sounds = new SoundBoard();

  private bumpTimer?: ReturnType<typeof setTimeout>;

  bump(direction: Direction) {
    this.sounds.play("blocked");
    const ring = document.querySelector("[data-focus-ring]");
    if (!ring) return;
    clearTimeout(this.bumpTimer);
    document.querySelector("[data-bump]")?.removeAttribute("data-bump");
    requestAnimationFrame(() => {
      if (!ring.hasAttribute("data-focus-ring")) return;
      ring.setAttribute("data-bump", direction);
      this.bumpTimer = setTimeout(() => ring.removeAttribute("data-bump"), 200);
    });
  }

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
