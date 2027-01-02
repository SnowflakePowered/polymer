import { createPackage } from "ext:polymer_digest/00_digest.js";
import { bindGrants } from "ext:polymer_grant/00_grant.js";
import { hosted } from "ext:polymer_plugin_runtime/01_jobs.js";
function bindArguments(args) {
  return bindGrants(args).map(argument => {
    if (argument?.__digestToken !== undefined) return createPackage(argument);
    if (argument?.package === undefined && argument?.launchSet === undefined) return argument;
    return {
      ...argument,
      ...(argument.package === undefined ? {} : { package: createPackage(argument.package) }),
      ...(argument.launchSet === undefined ? {} : {
        launchSet: argument.launchSet.map(disc => ({ ...disc, package: createPackage(disc.package) })),
      }),
    };
  });
}

async function invoke(entrypoint, path, args, job) {
  args = bindArguments(args);
  const namespace = await import(entrypoint);
  let receiver;
  let value;
  if (path[0] === "default") {
    value = namespace.default;
    receiver = namespace;
    for (const segment of path.slice(1)) {
      receiver = value;
      value = value?.[segment];
    }
  } else {
    value = namespace[path[0]];
    receiver = namespace;
    if (value === undefined) {
      receiver = namespace.default;
      value = receiver?.[path[0]];
    }
    for (const segment of path.slice(1)) {
      receiver = value;
      value = value?.[segment];
    }
  }
  if (typeof value !== "function") {
    throw new TypeError(`plugin export '${path.join(".")}' is not a function`);
  }
  const name = path.at(-1);
  if (name === "listCodes") {
    const { game, format, sources } = args[0];
    const listings = Object.create(null);
    for (const { modId, resource } of sources) {
      try {
        const root = __polymerFilesystem.content[resource];
        const entries = [];
        for await (const file of root) {
          if (file.kind !== "file") continue;
          for (const entry of await value.call(receiver, { game, format, file })) {
            entries.push({ ...entry, source: "user", category: "cheat", hardcore: "blocked" });
          }
        }
        listings[modId] = entries;
      } catch (error) {
        console.warn("Failed to list code pack", modId, error);
      }
    }
    if (typeof namespace.databaseCodes === "function") {
      try {
        const databases = await namespace.databaseCodes({ game, format });
        for (const [source, entries] of Object.entries(databases)) {
          if (/^[a-z][a-z0-9_.-]{0,63}$/i.test(source)) listings[args[0].plugin + ":" + source] = entries;
        }
      } catch (error) {
        console.warn("Failed to list code database", format, error);
      }
    }
    return listings;
  }
  if (name === "onImportResource") {
    const [source, { stage, name }] = args;
    const directory = __polymerResources.directory(stage);
    return hosted(job, () => value.call(receiver, source, { directory, name }));
  }
  if (name === "onCheckUpdates" || name === "onFetchUpdate") {
    const [item, descriptor] = args;
    let context = {};
    if (item.kind === "title") context = __polymerPlatform.updateContext(descriptor);
    if (item.kind === "resource" && name === "onFetchUpdate") {
      context = { directory: __polymerResources.directory(descriptor.stage) };
    }
    args = [item, context];
  }
  if (name === "onListResources" || name === "onCheckUpdates") {
    return hosted(job, async () => {
      const entries = [];
      for await (const entry of value.call(receiver, ...args)) entries.push(entry);
      return entries;
    });
  }
  if (name === "onFetchUpdate") {
    const result = await hosted(job, () => value.call(receiver, ...args));
    return args[0].kind === "title" ? __polymerPlatform.depot(result) : null;
  }
  if (name === "onBootstrap") {
    const result = await hosted(job, () => __polymerPlatform.bootstrap(receiver, ...args));
    return result === undefined ? null : result;
  }
  const result = await hosted(job, () => Reflect.apply(value, receiver, args));
  return result === undefined ? null : result;
}

async function invokeOptional(entrypoint, name, args) {
  args = bindArguments(args);
  const namespace = await import(entrypoint);
  let receiver = namespace;
  let value = namespace[name];
  if (value === undefined) {
    receiver = namespace.default;
    value = receiver?.[name];
  }
  if (value === undefined) return { found: false, value: null };
  if (typeof value !== "function") {
    throw new TypeError(`plugin export '${name}' is not a function`);
  }
  if (name === "onPluginLoad") args = [];
  const result = await Reflect.apply(value, receiver, args);
  return { found: true, value: result === undefined ? null : result };
}

async function exports(entrypoint) {
  const namespace = await import(entrypoint);
  const named = Object.entries(namespace);
  const fallback = namespace.default !== null && typeof namespace.default === "object"
    ? Object.entries(namespace.default)
    : [];
  const functions = [...new Set([...named, ...fallback].filter(([, value]) => typeof value === "function").map(([name]) => name))];
  return functions;
}

Object.defineProperty(globalThis, "__polymerPluginRuntime", {
  value: Object.freeze({ invoke, invokeOptional, exports }),
  configurable: false,
  enumerable: false,
  writable: false,
});

