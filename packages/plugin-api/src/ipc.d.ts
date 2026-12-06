/** A connection to a local pipe: a Windows named pipe, or a Unix socket in the user's runtime directory. */
export type IpcPipe = Readonly<{
  readable: ReadableStream<Uint8Array>;
  writable: WritableStream<Uint8Array>;
  /** Resolves once the pipe has closed, from either end. */
  closed: Promise<void>;
  close(): void;
}>;

/**
 * Connect to the local pipe `name`, which must match a pattern in
 * `[plugin.permissions.ipc].pipes`. Names are `/`-separated relative segments.
 */
export const connect: (name: string) => Promise<IpcPipe>;
