import {
  op_plugin_library_games_get,
  op_plugin_library_games_list,
  op_plugin_library_launchables_get,
} from "ext:core/ops";

function id(value, name) {
  if (typeof value !== "string" || !/^[0-9a-f]{32}$/.test(value)) {
    throw new TypeError(`${name} must be 32 lowercase hexadecimal characters`);
  }
  return value;
}

const library = Object.freeze({
  games: Object.freeze({
    list(query = {}) { return op_plugin_library_games_list(query); },
    get(rootBinaryId) { return op_plugin_library_games_get(id(rootBinaryId, "rootBinaryId")); },
  }),
  launchables: Object.freeze({
    get(launchableId) { return op_plugin_library_launchables_get(id(launchableId, "launchableId")); },
  }),
});

Object.defineProperty(globalThis, "__polymerLibrary", { value: library });
