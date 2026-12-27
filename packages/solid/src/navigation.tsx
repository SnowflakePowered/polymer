import { createContext, createSignal, onCleanup, useContext, type Accessor, type ParentProps } from "solid-js";
import { createTrackedEffect, onSettled, provider } from "#runtime";
import { NavigationRouter, type ScopeOptions } from "@polymer-fe/frontend/navigation";
export { embeddedRuntime } from "@polymer-fe/frontend/navigation";
export type { ActionHint, ActionName, Direction, FocusRingDelegate, InputAction, ScopeOptions } from "@polymer-fe/frontend/navigation";

export class NavigationController extends NavigationRouter {
  private readonly signals = {
    revision: createSignal(0),
    origin: createSignal<NavigationRouter["modality"]>("keyboard"),
    active: createSignal<Element | null>(null),
  };
  readonly version = this.signals.revision[0];
  readonly origin = this.signals.origin[0];
  readonly hints = () => { this.version(); this.signals.active[0](); return this.activeHints(); };
  readonly hasOverlay = () => { this.version(); return this.overlayOpen(); };

  constructor() {
    super();
    this.addEventListener("revision", () => this.signals.revision[1](this.revision));
    this.addEventListener("origin", () => this.signals.origin[1](this.modality));
    this.addEventListener("active", () => this.signals.active[1](this.active));
  }

  detach = () => {};

  attach(target: Document) {
    const focusout = () => queueMicrotask(this.updateRing);
    target.addEventListener("keydown", this.trapTab);
    target.addEventListener("focusout", focusout);
    this.detach = () => { target.removeEventListener("keydown", this.trapTab); target.removeEventListener("focusout", focusout); };
  }
}

const NavigationContext = createContext<NavigationController>();

const Provider = provider(NavigationContext);

export function NavigationProvider(props: ParentProps<{ controller: NavigationController }>) {
  onSettled(() => {
    const controller = props.controller;
    controller.attach(document);
    return controller.detach;
  });
  return <Provider value={props.controller}>{props.children}</Provider>;
}

export function useNavigation<T extends NavigationController = NavigationController>() {
  const value = useContext(NavigationContext);
  if (!value) throw new Error("useNavigation requires a NavigationProvider");
  return value as T;
}

export function useInputScope(options: Accessor<ScopeOptions>) {
  const navigation = useNavigation();
  createTrackedEffect(() => {
    const scope = options();
    if (scope.root && scope.enabled !== false) return navigation.register(scope);
  });
}

export function useFocusRing(root: () => Element | undefined, target: () => Element | null | undefined) {
  const navigation = useNavigation();
  onCleanup(navigation.delegateRing({ root, target }));
  createTrackedEffect(() => { target(); queueMicrotask(navigation.updateRing); });
}
