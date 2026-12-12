import { createEffect, createSignal, onCleanup } from "solid-js";
import { NavigationController as BaseNavigationController, useNavigation as useBaseNavigation, type InputAction } from "@polymer-fe/solid/navigation";
export * from "@polymer-fe/solid/navigation";

export class NavigationController extends BaseNavigationController {
  private readonly input = createSignal<InputAction["origin"] | "pointer">("keyboard");
  readonly lastInput = this.input[0];
  readonly pointed = () => this.input[1]("pointer");

  override dispatch(action: InputAction) {
    this.input[1](action.origin);
    return super.dispatch(action);
  }

  override attach(target: Document) {
    super.attach(target);
    this.track(target);
  }

  track(target: Document) {
    createEffect(() => target.documentElement.setAttribute("data-modality", this.lastInput()));
    target.addEventListener("mousedown", this.pointed);
    onCleanup(() => target.removeEventListener("mousedown", this.pointed));
  }
}

export const useNavigation = () => useBaseNavigation<NavigationController>();
