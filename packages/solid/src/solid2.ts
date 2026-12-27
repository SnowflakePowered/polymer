import { createEffect, createSignal, createStore as store, onCleanup, reconcile as reconcileStore, type Context, type NoFn } from "solid-js";
import { storePath } from "@solidjs/signals";
export { createTrackedEffect, onSettled, snapshot as unwrap } from "solid-js";

export const provider = <T>(context: Context<T>) => context;

export function createStore<T extends object>(initial: T) {
  const [state, set] = store<T>(initial as NoFn<T>);
  const path = storePath as (...args: unknown[]) => (draft: T) => void;
  const update = (...args: unknown[]) => set(path(...args));
  return [state, update] as const;
}

export function reconcile<T>(value: T, options?: { key: string }) {
  const apply = reconcileStore(value, options?.key);
  return (draft: T) => {
    apply(draft);
    return draft;
  };
}

type Source<S> = () => S | undefined | null | false;
type Fetcher<T, S> = (source: S) => T | Promise<T>;
type Resource<T> = readonly [
  (() => T) & { readonly loading: boolean; readonly error: Error | undefined; readonly state: "pending" | "ready" | "errored" | "unresolved" },
  { refetch(): Promise<void>; mutate(value: T | ((previous: T) => T)): void }
];

export function createResource<T>(fetch: () => T | Promise<T>, options: { initialValue: T }): Resource<T>;
export function createResource<T>(fetch: () => T | Promise<T>): Resource<T | undefined>;
export function createResource<T, S>(source: Source<S>, fetch: Fetcher<T, S>, options: { initialValue: T }): Resource<T>;
export function createResource<T, S>(source: Source<S>, fetch: Fetcher<T, S>): Resource<T | undefined>;
export function createResource<T, S>(source: Source<S> | (() => T | Promise<T>), fetch?: Fetcher<T, S> | { initialValue: T }, options?: { initialValue: T }): Resource<T | undefined> {
  const keyed = typeof fetch === "function";
  const key = keyed ? source as Source<S> : () => true as S;
  const load = keyed ? fetch : source as () => T | Promise<T>;
  const [value, setValue] = createSignal<T | undefined>(() => (keyed ? options : fetch)?.initialValue);
  const [error, setError] = createSignal<Error>();
  const [state, setState] = createSignal<"pending" | "ready" | "errored" | "unresolved">("pending");
  let revision = 0;
  const run = async (input: ReturnType<Source<S>>) => {
    const current = ++revision;
    setError(undefined);
    if (input == null || input === false) {
      setState("unresolved");
      return;
    }
    setState("pending");
    try {
      const result = await load(input);
      if (current !== revision) return;
      setValue(() => result);
      setState("ready");
    } catch (reason) {
      if (current !== revision) return;
      setError(reason instanceof Error ? reason : new Error(String(reason)));
      setState("errored");
    }
  };
  createEffect(key, input => { void run(input); });
  onCleanup(() => { revision++; });
  const read = Object.defineProperties(() => value(), {
    loading: { get: () => state() === "pending" },
    state: { get: state },
    error: { get: error },
  }) as Resource<T | undefined>[0];
  return [read, { refetch: () => run(key()), mutate: setValue }] as const;
}
