import { createEffect, onCleanup, onMount, type Context } from "solid-js";
export { createResource } from "solid-js";
export { createStore, reconcile, unwrap } from "solid-js/store";

export const provider = <T>(context: Context<T>) => context.Provider;

export function onSettled(setup: () => void | (() => void)) {
  onMount(() => {
    const cleanup = setup();
    if (cleanup) onCleanup(cleanup);
  });
}

export function createTrackedEffect(effect: () => void | (() => void)) {
  createEffect(() => {
    const cleanup = effect();
    if (cleanup) onCleanup(cleanup);
  });
}
