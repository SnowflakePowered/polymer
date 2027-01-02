import { fileSystemPath, hostPath } from "./00_infra.js";
import { Package } from "./00_package.js";
import {
  op_jobs_import,
  op_jobs_check_updates,
  op_jobs_fetch_update,
  op_library_import_key,
  op_library_keys_list,
  op_library_keys_platforms,
  op_library_keys_licensed,
  op_library_keys_remove,
  op_library_firmware_list,
  op_library_firmware_platforms,
  op_library_mods, op_library_games_list, op_library_games_platforms, op_library_games_get, op_library_games_delete,
  op_library_launchables_add, op_library_launchables_find, op_library_launchables_delete,
  op_library_metadata_add, op_library_metadata_update, op_library_metadata_delete,
  op_library_metadata_replace, op_library_metadata_set, op_library_metadata_text, op_library_metadata_url,
  op_library_migration_stage,
  op_library_sources_list, op_library_sources_add, op_library_sources_remove, op_library_sources_scan,
} from "ext:core/ops";

function uuid(value, name) {
  if (typeof value !== "string" || !/^[0-9a-f]{32}$/.test(value)) throw new TypeError(`${name} must be a lowercase 32-character UUID`);
  return value;
}

function optionalString(value, name) {
  if (value === undefined || value === null) return null;
  if (typeof value !== "string" || value.length === 0) throw new TypeError(`${name} must be a non-empty string`);
  return value;
}

function scalar(value) {
  if (typeof value === "string" || typeof value === "boolean") return value;
  if (typeof value === "number" && Number.isFinite(value)) return value;
  throw new TypeError("metadata scalar values must be strings, finite numbers, or booleans");
}

function metadataInput(input, sourceOverride) {
  if (input === null || typeof input !== "object" || Array.isArray(input)) throw new TypeError("metadata input must be an object");
  const key = optionalString(input.key, "key");
  const source = sourceOverride ?? optionalString(input.source, "source");
  if (key === null || !key.split(".").every(part => /^[A-Za-z0-9_-]+$/.test(part))) throw new TypeError("key must be a namespaced dotted identifier");
  if (source === null) throw new TypeError("source is required");
  const data = input.data;
  if (data === null || typeof data !== "object" || Array.isArray(data)) throw new TypeError("metadata data must be an object");
  const result = { key, source, kind: data.kind };
  switch (data.kind) {
    case "scalar": result.value = scalar(data.value); break;
    case "inline":
      if (!(data.bytes instanceof Uint8Array)) throw new TypeError("inline metadata bytes must be a Uint8Array");
      result.mediaType = optionalString(data.mediaType, "mediaType");
      if (result.mediaType === null) throw new TypeError("mediaType is required");
      result.bytes = Array.from(data.bytes);
      break;
    case "object":
      result.mediaType = optionalString(data.mediaType, "mediaType");
      result.path = optionalString(data.path, "path");
      if (result.mediaType === null || result.path === null) throw new TypeError("object metadata requires mediaType and path");
      break;
    default: throw new TypeError(`unknown metadata data kind '${data.kind}'`);
  }
  return result;
}

function count(value, name, fallback) {
  if (value === undefined || value === null) return fallback;
  if (!Number.isSafeInteger(value) || value < 0) throw new TypeError(`${name} must be a non-negative integer`);
  return value;
}

function metadataKeys(keys) {
  if (!Array.isArray(keys) || !keys.every(key => typeof key === "string" && key.length > 0)) throw new TypeError("metadataKeys must be an array of non-empty strings");
  return [...keys];
}

function gameQuery(options) {
  if (options === null || typeof options !== "object") throw new TypeError("options must be an object");
  if (options.text != null && typeof options.text !== "string") throw new TypeError("text must be a string");
  const platforms = options.platforms ?? [];
  if (!Array.isArray(platforms) || !platforms.every(platform => typeof platform === "string" && platform.length > 0)) throw new TypeError("platforms must be an array of non-empty strings");
  const where = options.where ?? {};
  if (typeof where !== "object" || Array.isArray(where)) throw new TypeError("where must be an object of metadata keys to scalar values");
  const sort = options.sort ?? "title";
  if (!["title", "platform", "added"].includes(sort)) throw new TypeError("sort must be 'title', 'platform', or 'added'");
  return {
    text: options.text ?? null, platforms: [...platforms], sort, descending: Boolean(options.descending),
    offset: count(options.offset, "offset", 0), limit: count(options.limit, "limit", 100),
    metadataKeys: options.metadataKeys == null ? null : metadataKeys(options.metadataKeys),
    where: Object.fromEntries(Object.entries(where).map(([key, value]) => [key, scalar(value)])),
  };
}

/** `path` against `root` unless absolute, with `.` and `..` resolved. */
function resolveHostPath(root, path) {
  const separator = root.includes("\\") ? "\\" : "/";
  const joined = /^(?:[A-Za-z]:)?[\\/]/.test(path) ? path : `${root}${separator}${path}`;
  const prefix = joined.match(/^(?:[A-Za-z]:)?[\\/]*/)[0];
  const parts = [];
  for (const part of joined.slice(prefix.length).split(/[\\/]+/)) {
    if (part === "..") parts.pop();
    else if (part && part !== ".") parts.push(part);
  }
  return prefix + parts.join(separator);
}

function hostKey(path) {
  return path.replaceAll("\\", "/").replace(/\/+$/, "").toLowerCase();
}

export function createLibrary(pluginApi) {
  const Library = new EventTarget();
  const changeMod = async command => {
    const result = await op_library_mods(command);
    Library.dispatchEvent(new CustomEvent("contentchange", { detail: Object.freeze({}) }));
    return result;
  };
  const games = Object.freeze({
    async list(options = {}) {
      const page = await op_library_games_list(gameQuery(options));
      return { ...page, games: page.games.map(game => ({ ...game, launchables: game.launchables.map(value => new Package(value)) })) };
    },
    platforms() { return op_library_games_platforms(); },
    async get(id) {
      const game = await op_library_games_get(uuid(id, "rootBinaryId"));
      return game == null ? game : { ...game, launchables: game.launchables.map(value => new Package(value)) };
    },
    delete(id) { return op_library_games_delete(uuid(id, "rootBinaryId")); },
  });
  const launchables = Object.freeze({
    async add(input) {
      if (input === null || typeof input !== "object") throw new TypeError("launchable input must be an object");
      const path = optionalString(input.path, "path");
      if (path === null) throw new TypeError("path is required");
      const artifact = input.artifact == null ? null : {
        storage: uuid(input.artifact.storage, "artifact.storage"),
        id: String(input.artifact.id),
        entrypoint: optionalString(input.artifact.entrypoint, "artifact.entrypoint"),
        package: optionalString(input.artifact.package, "artifact.package"),
      };
      const result = await op_library_launchables_add(path, optionalString(input.platform, "platform"), input.parentBinaryId == null ? null : uuid(input.parentBinaryId, "parentBinaryId"), artifact);
      return {
        ...result,
        launchable: new Package(result.launchable),
        imports: result.imports.map(item => ({ ...item, launchable: new Package(item.launchable) })),
      };
    },
    async find(uri) {
      if (typeof uri !== "string" || uri.length === 0) throw new TypeError("uri must be a non-empty string");
      const launchable = await op_library_launchables_find(uri);
      return launchable == null ? null : new Package(launchable);
    },
    delete(id) { return op_library_launchables_delete(uuid(id, "id")); },
  });
  const metadata = Object.freeze({
    add(root, input) { return op_library_metadata_add(uuid(root, "rootBinaryId"), metadataInput(input)); },
    update(id, input) { return op_library_metadata_update(uuid(id, "id"), metadataInput(input)); },
    delete(id) { return op_library_metadata_delete(uuid(id, "id")); },
    replace(root, source, inputs) {
      if (!Array.isArray(inputs)) throw new TypeError("inputs must be an array");
      source = optionalString(source, "source");
      if (source === null) throw new TypeError("source is required");
      return op_library_metadata_replace(uuid(root, "rootBinaryId"), source, inputs.map(input => metadataInput(input, source)));
    },
    set(root, key, value) {
      key = optionalString(key, "key");
      if (key === null || !key.split(".").every(part => /^[A-Za-z0-9_-]+$/.test(part))) throw new TypeError("key must be a namespaced dotted identifier");
      return op_library_metadata_set(uuid(root, "rootBinaryId"), key, value == null ? null : scalar(value));
    },
    text(id) { return op_library_metadata_text(uuid(id, "id")); },
    url(id) { return op_library_metadata_url(uuid(id, "id")); },
  });
  const sources = new EventTarget();
  Object.defineProperties(sources, {
    list: { value: () => op_library_sources_list() },
    add: { value: async folder => op_library_sources_add(hostPath(folder, "folder")) },
    remove: { value: id => op_library_sources_remove(uuid(id, "id")) },
    scan: { value: id => op_library_sources_scan(uuid(id, "id")) },
  });
  Object.defineProperties(Library, {
    sources: { value: sources, enumerable: true },
    updates: { value: Object.freeze({
      check: launchableId => op_jobs_check_updates(uuid(launchableId, "launchableId")),
      fetch: (launchableId, candidate) => op_jobs_fetch_update(uuid(launchableId, "launchableId"), candidate),
    }) },
    migrate: { value: async (pluginId, folder) => {
      const root = fileSystemPath(folder);
      if (root === undefined) throw new TypeError("folder must be a picked FileSystemDirectoryHandle");
      const migrator = pluginApi.get(pluginId);
      if (migrator?.class !== "migration") throw new TypeError(`'${pluginId}' is not a migration plugin`);
      const discovery = await migrator.exports.onDiscover(folder);
      const folders = [...new Set((discovery?.folders ?? []).map(path => resolveHostPath(root, String(path))))];
      const files = (discovery?.files ?? []).map(file => ({ path: resolveHostPath(root, String(file.path)), metadata: file.metadata ?? {} }));
      await op_library_migration_stage(pluginId, files.filter(file => Object.keys(file.metadata).length));
      const sources = [];
      for (const path of folders) sources.push(await op_library_sources_add(path));
      const covered = folders.map(hostKey);
      const jobs = [];
      for (const file of files) {
        const key = hostKey(file.path);
        if (!covered.some(root => key.startsWith(`${root}/`))) jobs.push(await op_jobs_import(file.path, null));
      }
      return { sources, jobs };
    } },
    import: { value: async input => {
      if (input === null || typeof input !== "object") throw new TypeError("import input must be an object");
      return op_jobs_import(hostPath(input.path, "path"), optionalString(input.storage, "storage"));
    } },
    importKey: { value: async (platform, namespace, key, titleid) => {
      platform = optionalString(platform, "platform");
      if (platform === null) throw new TypeError("platform is required");
      if (namespace !== "system" && namespace !== "content") throw new TypeError("namespace must be system or content");
      if (typeof key === "string") {
        if (key.length === 0 || key.length % 2 !== 0 || !/^[0-9a-f]+$/i.test(key)) throw new TypeError("key must be an even-length hexadecimal string");
        const bytes = new Uint8Array(key.length / 2);
        for (let i = 0; i < bytes.length; i++) bytes[i] = Number.parseInt(key.slice(i * 2, i * 2 + 2), 16);
        key = bytes;
      }
      if (!(key instanceof Uint8Array) || key.length === 0) throw new TypeError("key must be a non-empty Uint8Array or hexadecimal string");
      const imported = await op_library_import_key(platform, namespace, Array.from(key), optionalString(titleid, "titleid"));
      Library.dispatchEvent(new CustomEvent("contentchange", { detail: Object.freeze({ platform }) }));
      return imported;
    } },
    firmware: { value: Object.freeze({
      list(platform) {
        platform = optionalString(platform, "platform");
        if (platform === null) throw new TypeError("platform is required");
        return op_library_firmware_list(platform);
      },
      platforms() { return op_library_firmware_platforms(); },
    }) },
    keys: { value: Object.freeze({
      list(platform, options) {
        platform = optionalString(platform, "platform");
        if (platform === null) throw new TypeError("platform is required");
        const namespace = optionalString(options?.namespace, "namespace");
        if (namespace !== null && namespace !== "system" && namespace !== "content") throw new TypeError("namespace must be system or content");
        return op_library_keys_list(platform, namespace);
      },
      platforms() { return op_library_keys_platforms(); },
      licensed(platform, titleId) {
        platform = optionalString(platform, "platform");
        titleId = optionalString(titleId, "titleId");
        if (platform === null || titleId === null) throw new TypeError("platform and titleId are required");
        return op_library_keys_licensed(platform, titleId);
      },
      async remove(platform, namespace, id) {
        platform = optionalString(platform, "platform");
        id = optionalString(id, "id");
        if (platform === null || id === null) throw new TypeError("platform and id are required");
        if (namespace !== "system" && namespace !== "content") throw new TypeError("namespace must be system or content");
        const removed = await op_library_keys_remove(platform, namespace, id);
        if (removed) Library.dispatchEvent(new CustomEvent("contentchange", { detail: Object.freeze({ platform }) }));
        return removed;
      },
    }), enumerable: true },
    mods: { value: Object.freeze({
      formats: () => op_library_mods({ op: "formats" }),
      list: () => op_library_mods({ op: "list" }),
      summary: game => op_library_mods({ op: "summary", game }),
      compatible: base => op_library_mods({ op: "compatible", base }),
      remove: id => changeMod({ op: "remove", id }),
      variant: id => op_library_mods({ op: "variant", id }),
      create: (name, discs, revisions = {}) => changeMod({ op: "create", name, discs, revisions }),
      update: (id, name, discs, revisions = {}) => changeMod({ op: "update", id, name, discs, revisions }),
      stack: Object.freeze({
        get: game => op_library_mods({ op: "stack", game }),
        set: (game, bindings) => changeMod({ op: "setStack", game, bindings }),
      }),
      codes: Object.freeze({
        list: game => op_library_mods({ op: "codes", game }),
        toggle: (game, format, source, id, enabled, value) => changeMod({ op: "toggle", game, format, source, id, enabled, value }),
      }),
    }), enumerable: true },
    games: { value: games, enumerable: true },
    launchables: { value: launchables, enumerable: true },
    metadata: { value: metadata, enumerable: true },
  });
  return Object.freeze({
    Library,
    metadataChanged(detail) {
      Library.dispatchEvent(new CustomEvent("metadatachange", { detail: Object.freeze({ ...detail, keys: Object.freeze(detail.keys) }) }));
    },
    contentChanged(detail) {
      Library.dispatchEvent(new CustomEvent("contentchange", { detail: Object.freeze(detail) }));
    },
    sourcesChanged(detail) {
      sources.dispatchEvent(new CustomEvent("change", { detail: Object.freeze(detail.map(Object.freeze)) }));
    },
  });
}
