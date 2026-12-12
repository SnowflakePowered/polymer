export type SaveStateScreenshot = Readonly<{ bytes: Uint8Array; type: string }>;

export interface SaveState {
  readonly slot: number;
  readonly createdAt: Date;
  readonly label: string | null;
  readonly screenshot: SaveStateScreenshot | null;
}

export type SaveStateOptions = {
  /** Defaults to the lowest empty slot, or the oldest entry when all are full. */
  slot?: number;
  label?: string | null;
  createdAt?: Date;
  screenshot?: SaveStateScreenshot | null;
  timeoutMs?: number;
};

/**
 * In-memory save states for one launch, cleared when it closes. Saves and restores run in order.
 * Events: `save` and `restore` (detail: SaveState), `change` (detail: entries).
 */
export interface SaveStateStore extends EventTarget {
  readonly capacity: number;
  /** Newest first, one per slot. */
  readonly entries: readonly SaveState[];
  get(slot: number): SaveState | null;
  save(options?: SaveStateOptions): Promise<SaveState>;
  /** Rejects NotFoundError when the slot is empty. */
  restore(target: number | SaveState, options?: { timeoutMs?: number }): Promise<void>;
  /** Forgets the entry without calling the plugin. */
  delete(target: number | SaveState): void;
}
