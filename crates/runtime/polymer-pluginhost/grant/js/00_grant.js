import { installFileSystem } from "ext:polymer_file_system_access/file_system_access.js";

const paths = new WeakMap();
const { handle } = installFileSystem((value, path) => paths.set(value, path));

export function bindGrants(value) {
  if (Array.isArray(value)) return value.map(bindGrants);
  if (value === null || typeof value !== "object") return value;
  if (typeof value.__grant === "string") return handle(value.kind, value.__grant);
  return Object.fromEntries(Object.entries(value).map(([key, child]) => [key, bindGrants(child)]));
}

export function grantedFile(value) {
  return value?.kind === "file" ? paths.get(value) : undefined;
}
