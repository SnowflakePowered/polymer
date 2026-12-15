import { op_secrets_get, op_secrets_hosts, op_secrets_invalidate, op_secrets_scrub } from "ext:core/ops";

const secrets = Object.freeze({
  async get(id) {
    if (typeof id !== "string" || !id) throw new TypeError("secret ID must be a nonempty string");
    const value = await op_secrets_get(id);
    return value === null ? null : Object.freeze(value);
  },
  async invalidate(id) {
    if (typeof id !== "string" || !id) throw new TypeError("secret ID must be a nonempty string");
    await op_secrets_invalidate(id);
  },
});

const hosts = op_secrets_hosts();
if (hosts.length > 0) {
  const fetch = globalThis.fetch;
  const textual = /^(text\/|application\/(.+\+)?(json|xml))/;
  Object.defineProperty(globalThis, "fetch", {
    configurable: true,
    writable: true,
    value: async (input, init) => {
      const response = await fetch(input, init);
      const url = response.url ? new URL(response.url) : null;
      const host = url?.host ?? "";
      if (!url || !(hosts.includes(host) || hosts.includes(url.hostname))) return response;
      if (!textual.test(response.headers.get("content-type") ?? "")) return response;
      const body = op_secrets_scrub(host, await response.text());
      return new Response(body, { status: response.status, statusText: response.statusText, headers: response.headers });
    },
  });
}

Object.defineProperty(globalThis, "__polymerSecrets", { value: Object.freeze({ secrets }) });
