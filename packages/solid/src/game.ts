import { createMemo, createSignal, createTrackedEffect, onCleanup, snapshot } from "solid-js";
import type { AudioState, GameLauncher } from "@polymer-fe/frontend/launch";
import type { PauseRegistry } from "@polymer-fe/frontend/pause";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import type { LaunchInstance, LaunchRequest, SaveState, SaveStateStore } from "@polymer-fe/frontend";

export type GameSessionOptions = Readonly<{
  games: GameLauncher;
  request(): LaunchRequest | null;
  launch(): LaunchInstance | null;
  launched(instance: LaunchInstance): void;
  ready(instance: LaunchInstance): void;
  audio(state: AudioState): void;
  surfaces?(): void;
  finished(error?: string): void;
  failed(error: unknown): void;
}>;

export function useGameSession(options: GameSessionOptions) {
  const elements = new Map<number, HTMLElement>();
  let sequence = 0, bound = -1, unbind = () => {};
  onCleanup(() => { sequence++; unbind(); });

  const bind = (instance: LaunchInstance) => {
    if (bound === instance.id) return;
    unbind();
    bound = instance.id;
    unbind = options.games.watch(instance, {
      ready: () => options.ready(instance),
      audio: options.audio,
      surfaces: () => options.surfaces?.(),
      finished: options.finished,
    });
  };

  createTrackedEffect(() => { const launch = options.launch(); if (launch) bind(launch); });
  createTrackedEffect(() => {
    const request = options.request(), current = ++sequence;
    if (!request || options.launch()) return;
    options.games.start(snapshot(request), index => elements.get(index), () => current !== sequence || options.request() !== request)
      .then(instance => { if (instance) { options.launched(instance); bind(instance); } }, options.failed);
  });

  const indices = createMemo(() => {
    const surfaces = options.request()?.surfaces ?? options.launch()?.request.surfaces;
    return surfaces?.length ? surfaces.map(surface => surface.index) : [0];
  });
  const register = (index: number) => (element: HTMLElement) => {
    element.setAttribute("src", String(index));
    elements.set(index, element);
  };
  return { elements, indices, register };
}

export function usePauseLease(pauses: PauseRegistry, launch: () => LaunchInstance | null, active: () => unknown) {
  createTrackedEffect(() => {
    const instance = launch();
    if (!instance || !active()) return;
    const release = pauses.acquire(instance);
    return () => void release().catch(error => console.error("Failed to resume emulator", error));
  });
}

/** The index of the disc `launch` plays, following its disc changes. */
export function useCurrentDisc(launch: () => LaunchInstance | null) {
  const [current, setCurrent] = createSignal(0);
  createTrackedEffect(() => {
    const instance = launch();
    if (!instance) return;
    setCurrent(instance.currentDiscIndex);
    const changed = (event: Event) => setCurrent((event as CustomEvent<{ index: number }>).detail.index);
    instance.addEventListener("discchange", changed);
    return () => instance.removeEventListener("discchange", changed);
  });
  return current;
}

export function useSaveStateSlots(store: SaveStateStore, failed: (error: unknown) => void) {
  const [entries, setEntries] = createSignal(store.entries);
  const [pending, setPending] = createSignal<number | null>(null);
  const changed = (event: Event) => setEntries((event as CustomEvent<readonly SaveState[]>).detail);
  store.addEventListener("change", changed);
  onCleanup(() => store.removeEventListener("change", changed));
  const slots = () => { entries(); return SaveStateSlots.slots(store); };
  const run = (slot: number, task: () => Promise<unknown>) => {
    if (pending() !== null) return;
    setPending(slot);
    void task().catch(failed).finally(() => setPending(null));
  };
  return { slots, pending, run };
}
