// Plugin channels: byte mailboxes that guest code writes into, answered by a plugin handler.
import {
  op_channel_create,
  op_channel_prompt,
  op_channel_receive,
  op_channel_reply,
  op_channel_request,
} from "ext:core/ops";

const channels = new WeakMap();
let created = 0;

async function serve(id, handler) {
  for (let message; (message = await op_channel_receive(id)) !== null;) {
    Promise.resolve()
      .then(() => handler(new Uint8Array(message.data)))
      .then((reply) => op_channel_reply(id, message.id, reply ?? new Uint8Array()))
      .catch((error) => console.error(`polymer: channel handler failed: ${error?.stack ?? error}`));
  }
}

class Channel {
  constructor(handler) {
    if (handler !== undefined && typeof handler !== "function") {
      throw new TypeError("a Channel handler must be a function");
    }
    const id = op_channel_create();
    created += 1;
    channels.set(this, id);
    if (handler) serve(id, handler);
    Object.freeze(this);
  }

  async request(bytes) {
    if (!(bytes instanceof Uint8Array)) throw new TypeError("a channel request must be a Uint8Array");
    return new Uint8Array(await op_channel_request(channels.get(this), bytes));
  }
}

async function prompt(request) {
  return await op_channel_prompt({ error: null, ...request });
}

Object.defineProperty(globalThis, "__polymerChannels", {
  value: Object.freeze({
    Channel,
    prompt,
    id: (value) => channels.get(value),
    hasChannels: () => created !== 0,
  }),
  configurable: false,
  enumerable: false,
  writable: false,
});
