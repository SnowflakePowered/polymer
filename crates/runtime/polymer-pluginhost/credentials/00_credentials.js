import { op_credentials_get, op_credentials_session_fetch } from "ext:core/ops";

const credentials = Object.freeze({
  async get(id) {
    if (typeof id !== "string" || !id) throw new TypeError("credential ID must be a nonempty string");
    const value = await op_credentials_get(id);
    if (value === null) return null;
    return Object.freeze({
      username: value.username,
      secrets: Object.freeze(value.secrets),
      options: Object.freeze(value.options),
    });
  },
});

const strings = (value, name) => {
  if (value === null || typeof value !== "object" || Object.values(value).some(item => typeof item !== "string"))
    throw new TypeError(`${name} must be an object of strings`);
  return { ...value };
};

const session = Object.freeze({
  async fetch(url, init = {}) {
    if (typeof url !== "string") throw new TypeError("session.fetch requires a URL string");
    const method = init.method ?? "GET";
    if (method !== "GET" && method !== "POST") throw new TypeError("session.fetch supports only GET and POST");
    if (init.body !== undefined && typeof init.body !== "string") throw new TypeError("session.fetch body must be a string");
    const response = await op_credentials_session_fetch({
      url,
      method,
      headers: strings(init.headers ?? {}, "session.fetch headers"),
      body: init.body ?? null,
    });
    return Object.freeze(response);
  },
});

async function exported(entrypoint, name) {
  const namespace = await import(entrypoint);
  let receiver = namespace;
  let value = namespace[name];
  if (value === undefined) {
    receiver = namespace.default;
    value = receiver?.[name];
  }
  if (typeof value !== "function") throw new TypeError(`plugins declaring credentials must export '${name}'`);
  return [value, receiver];
}

async function authenticate(entrypoint, id, captured) {
  const [onAuthenticate, receiver] = await exported(entrypoint, "onAuthenticate");
  const result = await Reflect.apply(onAuthenticate, receiver, [id, Object.freeze({ ...captured }), session]);
  if (result === null || typeof result !== "object" || typeof result.username !== "string")
    throw new TypeError("onAuthenticate must return { username, secrets }");
  return { username: result.username, secrets: strings(result.secrets, "credential secrets") };
}

async function validate(entrypoint, id, stored) {
  const [onValidate, receiver] = await exported(entrypoint, "onValidate");
  const result = await Reflect.apply(onValidate, receiver, [id, Object.freeze({
    username: stored.username,
    secrets: Object.freeze({ ...stored.secrets }),
  })]);
  if (typeof result !== "boolean") throw new TypeError("onValidate must return a boolean");
  return result;
}

Object.defineProperty(globalThis, "__polymerCredentials", {
  value: Object.freeze({ credentials, authenticate, validate }),
});
