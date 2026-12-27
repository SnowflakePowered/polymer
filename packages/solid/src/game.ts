import { createMemo, createSignal, createEffect, onCleanup, snapshot } from "solid-js";
import { GameLauncher, type AudioState, type LaunchIssueKind, type LaunchMessage, type LaunchSuspend } from "@polymer-fe/frontend/launch";
import type { NotificationCenter } from "@polymer-fe/frontend/notifications";
import type { PauseRegistry } from "@polymer-fe/frontend/pause";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import type { AchievementSession, AchievementUnlock, LaunchInstance, LaunchRequest, PackageConfiguration, SaveState, SaveStateStore } from "@polymer-fe/frontend";

export type GameSessionOptions = Readonly<{
  games: GameLauncher;
  notifications?: NotificationCenter;
  request(): LaunchRequest | null;
  launch(): LaunchInstance | null;
  launched(instance: LaunchInstance): void;
  ready(instance: LaunchInstance): void;
  audio(state: AudioState): void;
  surfaces?(): void;
  disc?(index: number): void;
  achievements?(session: AchievementSession | null): void;
  achievement?(unlock: AchievementUnlock): void;
  message?(message: LaunchMessage): void;
  suspend?(info: LaunchSuspend): void;
  issue?(kind: LaunchIssueKind, message: string): void;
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
    const stopWatch = options.games.watch(instance, {
      ready: () => options.ready(instance),
      audio: options.audio,
      surfaces: () => options.surfaces?.(),
      disc: options.disc,
      achievements: options.achievements,
      achievement: options.achievement,
      message: options.message,
      suspend: options.suspend,
      issue: options.issue,
      finished: options.finished,
    });
    const stopNotify = options.notifications?.watchLaunch(instance);
    unbind = () => {
      stopNotify?.();
      stopWatch();
    };
  };

  createEffect(options.launch, launch => { if (launch) bind(launch); });
  createEffect(() => options.launch() ? null : options.request(), request => {
    const current = ++sequence;
    if (!request) return;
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

export function useDualScreen(
  launch: () => LaunchInstance | null,
  draft: () => PackageConfiguration | null,
  request?: () => LaunchRequest | null,
) {
  return createMemo(() => GameLauncher.isDualScreen(launch(), draft(), request?.()));
}

export function usePauseLease(
  pauses: PauseRegistry,
  launch: () => LaunchInstance | null,
  active: () => unknown,
  releaseRef?: (release: (() => Promise<void>) | null) => void,
) {
  createEffect(() => active() ? launch() : null, instance => {
    if (!instance) {
      releaseRef?.(null);
      return;
    }
    const release = pauses.acquire(instance);
    releaseRef?.(release);
    return () => {
      releaseRef?.(null);
      void release().catch(error => console.error("Failed to resume emulator", error));
    };
  });
}

export function useCurrentDisc(launch: () => LaunchInstance | null) {
  const [current, setCurrent] = createSignal(0);
  createEffect(launch, instance => {
    if (!instance) return;
    setCurrent(instance.currentDiscIndex);
    const changed = (event: Event) => setCurrent((event as CustomEvent<{ index: number }>).detail.index);
    instance.addEventListener("discchange", changed);
    return () => instance.removeEventListener("discchange", changed);
  });
  return current;
}

export function useDiscSwitcher(launch: () => LaunchInstance | null, failed: (error: unknown) => void) {
  const current = useCurrentDisc(launch);
  const [changing, setChanging] = createSignal(false);
  const discs = () => launch()?.getLaunchSet() ?? [];
  const canChange = () => discs().length > 1 && !!launch()?.canChangeDisc;
  const change = (index: number) => {
    const active = launch();
    if (!active || changing() || index === current()) return;
    setChanging(true);
    void active.changeDisc(index).catch(failed).finally(() => setChanging(false));
  };
  const next = () => {
    const total = discs().length;
    if (total > 1) change((current() + 1) % total);
  };
  return { discs, current, canChange, changing, change, next };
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
