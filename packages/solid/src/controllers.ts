import { createSignal, createTrackedEffect, onSettled } from "solid-js";
import type { ControllerMapping, ControllerPlayer, ManagedControllerDevice } from "@polymer-fe/frontend";
import { ControllerOrder } from "@polymer-fe/frontend/controller-order";
import { errorMessage } from "@polymer-fe/frontend/format";
import { InputCapture, type InputCaptureOptions } from "@polymer-fe/frontend/mapping";

export type ControllerOrderOptions = Readonly<{
  target?: () => EventTarget | null | undefined;
  onDone?: () => void;
}>;

export function useControllerOrder(mappings: () => readonly ControllerMapping[], options?: ControllerOrderOptions) {
  const order = new ControllerOrder(window.Polymer.controllers, mappings());
  const [revision, setRevision] = createSignal(0);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const bump = () => setRevision(value => value + 1);
  const fail = (reason: unknown) => setError(errorMessage(reason));
  const onError = (event: Event) => fail((event as CustomEvent<unknown>).detail);

  onSettled(() => {
    order.addEventListener("change", bump);
    order.addEventListener("error", onError);
    const target = options?.target ? (options.target() ?? window) : window;
    void order.start(target).catch(fail);
    return () => {
      order.removeEventListener("change", bump);
      order.removeEventListener("error", onError);
      order.dispose();
    };
  });

  const commit = async () => {
    if (busy()) return false;
    setBusy(true);
    setError(null);
    try {
      await order.commit();
      options?.onDone?.();
      return true;
    } catch (reason) {
      fail(reason);
      return false;
    } finally {
      setBusy(false);
    }
  };

  return {
    order,
    revision,
    busy,
    error,
    setError,
    ready: () => { revision(); return order.session !== null; },
    discovering: () => { revision(); return order.discovering; },
    availability: () => { revision(); return order.availability; },
    players: () => { revision(); return order.players; },
    slots: () => { revision(); return order.slots; },
    groups: () => order.groups,
    lesserGroup: () => { revision(); return order.lesserGroup; },
    candidates: () => { revision(); return order.candidates; },
    controllerAt: (index: number): ManagedControllerDevice | null => { revision(); return order.controllerAt(index); },
    setLesserGroup: (group: string | null) => order.setLesserGroup(group),
    connect: (id: string) => void order.connect(id).catch(fail),
    join: (source: Parameters<ControllerOrder["join"]>[0]) => void order.join(source).catch(fail),
    commit,
  };
}

export function usePlayers() {
  const controllers = window.Polymer.controllers;
  const [players, setPlayers] = createSignal<readonly ControllerPlayer[]>([...controllers.players]);
  onSettled(() => {
    const changed = () => setPlayers([...controllers.players]);
    for (const event of ["statechange", "playerchange"]) controllers.addEventListener(event, changed);
    return () => { for (const event of ["statechange", "playerchange"]) controllers.removeEventListener(event, changed); };
  });
  return players;
}

export function useInputCapture(options: () => InputCaptureOptions | null | undefined) {
  createTrackedEffect(() => {
    const active = options();
    if (!active) return;
    return new InputCapture(active).dispose;
  });
}
