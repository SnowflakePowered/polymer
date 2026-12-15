import { IndexMirror } from "./index-mirror";
import { Keyserver } from "./keyserver";
import { Nonce } from "./nonce";

export default {
  async fetch(request, env): Promise<Response> {
    const { pathname } = new URL(request.url);
    const { success } = await env.LIMITER.limit({ key: request.headers.get("CF-Connecting-IP") ?? "unknown" });
    if (!success) return Keyserver.reply(429, { error: "too many requests" });
    if (request.method === "GET" && pathname === "/v1/nonce") return Keyserver.reply(200, await (await Nonce.create(env)).issue());
    if (request.method !== "POST" || (pathname !== "/v1/attest" && pathname !== "/v1/attest/debug")) {
      return Keyserver.reply(404, { error: "not found" });
    }
    const body = await request.json().catch(() => null);
    if (typeof body !== "object" || body === null) return Keyserver.reply(400, { error: "expected a JSON object" });
    const keyserver = await Keyserver.create(env);
    if (!keyserver) return Keyserver.reply(503, { error: "the plugin index has not been mirrored yet" });
    return pathname === "/v1/attest" ? keyserver.release(body) : keyserver.debug(body, env.ORIGIN);
  },

  async scheduled(_controller, env): Promise<void> {
    await IndexMirror.sync(env);
  },
} satisfies ExportedHandler<Env>;
