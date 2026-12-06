import { core } from "ext:core/mod.js";
import { op_ipc_connect, op_ipc_read, op_ipc_write } from "ext:core/ops";

async function connect(name) {
  const rid = await op_ipc_connect(String(name));
  let resolveClosed;
  const closed = new Promise(resolve => { resolveClosed = resolve; });
  let open = true;
  const close = () => {
    if (!open) return;
    open = false;
    core.tryClose(rid);
    resolveClosed();
  };
  const readable = new ReadableStream({
    async pull(controller) {
      let chunk;
      try {
        chunk = await op_ipc_read(rid);
      } catch (error) {
        close();
        controller.error(error);
        return;
      }
      if (chunk === null) {
        close();
        controller.close();
        return;
      }
      controller.enqueue(chunk);
    },
    cancel: close,
  });
  const writable = new WritableStream({
    async write(chunk) {
      if (!(chunk instanceof Uint8Array)) chunk = new TextEncoder().encode(String(chunk));
      try {
        await op_ipc_write(rid, chunk);
      } catch (error) {
        close();
        throw error;
      }
    },
    close,
    abort: close,
  });
  return Object.freeze({ readable, writable, closed, close });
}

Object.defineProperty(globalThis, "__polymerIpc", { value: Object.freeze({ connect }) });
