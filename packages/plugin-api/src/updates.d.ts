import type { ContentUpdate, UpdateQuery } from "./api.d.ts";

export function runtimeUpdates<T extends { version: string }>(
    runtime: { release(id: string): Promise<T>; update(sources: readonly T[]): Promise<void> },
    id: string,
): {
    onCheckUpdates(query: UpdateQuery): AsyncIterable<ContentUpdate<T>>;
    onFetchUpdate(candidate: ContentUpdate<T>): Promise<void>;
};
