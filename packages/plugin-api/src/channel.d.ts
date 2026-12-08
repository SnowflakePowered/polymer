export type ChannelHandler = (request: Uint8Array) => Uint8Array | void | Promise<Uint8Array | void>;

/**
 * A byte channel between the plugin and guest code while the game runs.
 *
 * Mounted, it is a mailbox directory: guest code writes a `request-<id>` file, `handler` receives its
 * bytes when the guest closes it, and the bytes the handler returns appear as `reply-<id>`.
 * Listed with a hook script as `{ script, channel }`, the script receives its end of the channel and
 * answers `request`.
 */
export declare class Channel {
    constructor(handler?: ChannelHandler);
    /** Sends `bytes` to the hook script attached to this channel and resolves with its answer. */
    request(bytes: Uint8Array): Promise<Uint8Array>;
    private readonly brand: never;
}
