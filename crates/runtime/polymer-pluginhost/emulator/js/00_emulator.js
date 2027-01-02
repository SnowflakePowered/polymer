import { createPackage } from "ext:polymer_digest/00_digest.js";
import { op_emulator_not_installed } from "ext:core/ops";

class EmulatorNotInstalledError extends Error {
  constructor(packageName, message = `Install ${packageName}, then launch again.`) {
    super(message);
    this.name = "EmulatorNotInstalledError";
    this.packageName = packageName;
  }
}

async function launch(entrypoint, args, configurationId, explicitDefault) {
  const module = await import(entrypoint);
  const receiver = !explicitDefault && typeof module.onLaunch === "function"
    ? module
    : module.default;
  const onLaunch = receiver?.onLaunch;
  if (typeof onLaunch !== "function") {
    throw new TypeError("plugin export 'onLaunch' is not a function");
  }

  const launchSet = args.launchSet;
  if (!Array.isArray(launchSet) || launchSet.length === 0) {
    throw new TypeError("onLaunch requires a nonempty launchSet");
  }
  if (launchSet.some(disc => disc?.package == null || typeof disc.package !== "object")) {
    throw new TypeError("each launchSet entry requires a package");
  }
  const initialDiscIndex = args.initialDiscIndex ?? 0;
  if (!Number.isInteger(initialDiscIndex) || initialDiscIndex < 0 || initialDiscIndex >= launchSet.length) {
    throw new RangeError("initialDiscIndex is outside the launch set");
  }
  const discs = Object.freeze(launchSet.map(disc => Object.freeze({
    package: __polymerFilesystem.bindPackage(createPackage(disc.package)),
  })));
  args.launchSet = discs;
  args.initialDiscIndex = initialDiscIndex;
  args.addons = Object.freeze((args.addons ?? []).map(addon => Object.freeze({
    ...addon,
    ...(addon.file ? { file: __polymerFilesystem.fileResource(addon.file) }
      : { installed: Object.freeze({ ...addon.installed }) }),
  })));

  const configuration = __polymerPluginHost.configuration(configurationId);
  args.configuration = configuration;
  args.filesystem = __polymerFilesystem.filesystem;
  args.storage = __polymerFilesystem.storage;
  const emulator = __polymerPlugin.manifest.emulator;
  const supported = new Set([...(emulator?.["console-mods"] ?? []), ...(emulator?.["mod-formats"] ?? []).map(format => format.id)]);
  args.mods = Object.freeze((args.mods ?? []).filter(info => info.required || supported.has(info.format)).map(({ resource, ...info }) => {
    if (!supported.has(info.format)) throw new Error("This emulator does not support " + info.format);
    const root = info.file ? __polymerFilesystem.fileResource(info.file) : __polymerFilesystem.content[resource];
    delete info.file;
    if (!root) throw new Error("Missing content resource for " + info.format);
    return Object.freeze({ ...info, root });
  }));
  args.codes = Object.freeze((args.codes ?? []).filter(code => supported.has(code.format)));
  args.prompt = __polymerChannels.prompt;
  args.firmwareStore = __polymerFirmware.store;
  args.keyStore = __polymerKeys.reader;
  const parserReceiver = typeof module.onParseHotkey === "function" ? module : receiver;
  const actions = __polymerActions.create(configurationId, parserReceiver?.onParseHotkey);
  args.saveStates = Object.freeze({
    directory: __polymerFilesystem.createSaveStateDirectory(),
    quickResume: __polymerFilesystem.quickResume,
  });

  const controllerReceiver = typeof module.onControllerChanged === "function" ? module : receiver;
  const onControllerChanged = controllerReceiver?.onControllerChanged;
  const pauseReceiver = typeof module.onPauseResume === "function" ? module : receiver;
  const onPauseResume = pauseReceiver?.onPauseResume;
  const stateSaveReceiver = typeof module.onStateSave === "function" ? module : receiver;
  const onStateSave = stateSaveReceiver?.onStateSave;
  const stateResumeReceiver = typeof module.onStateResume === "function" ? module : receiver;
  const onStateResume = stateResumeReceiver?.onStateResume;
  const quitReceiver = typeof module.onQuit === "function" ? module : receiver;
  const onQuit = quitReceiver?.onQuit;
  const discReceiver = typeof module.onDiscChange === "function" ? module : receiver;
  const onDiscChange = discReceiver?.onDiscChange;
  const saveCheckpointReceiver = typeof module.onSaveCheckpoint === "function" ? module : receiver;
  const onSaveCheckpoint = saveCheckpointReceiver?.onSaveCheckpoint;
  const discChanges = launchSet.length > 1 && typeof onDiscChange === "function";

  let result;
  try {
    if (args.codes.length) await module.applyCodes(args);
    result = await Reflect.apply(onLaunch, receiver, [args]);
  } catch (error) {
    if (error instanceof EmulatorNotInstalledError && __polymerFilesystem.installed === null) {
      op_emulator_not_installed(error.packageName);
    }
    throw error;
  }
  const quickResumeAccepted = args.saveStates.quickResume !== null
    && result?.quickResume === args.saveStates.quickResume;
  const quickResumeScreenshot = quickResumeAccepted
    && args.saveStates.quickResume.screenshot !== null
    ? await args.saveStates.quickResume.screenshot.bytes()
    : null;
  const controllerChanges = typeof onControllerChanged === "function"
    || __polymerFilesystem.hasConfigurationMounts();
  const pauseResume = typeof onPauseResume === "function";
  const stateSave = typeof onStateSave === "function";
  const stateResume = typeof onStateResume === "function";
  const quit = typeof onQuit === "function";
  const saveCheckpoint = typeof onSaveCheckpoint === "function";
  const resolutions = new Map();
  const surfaces = result?.surfaces?.map(surface => {
    if (typeof surface.resolution !== "function") return surface;
    resolutions.set(surface.index, surface.resolution);
    return { ...surface, resolution: undefined, dynamicResolution: true };
  });

  if (controllerChanges || pauseResume || stateSave || stateResume || quit || discChanges
    || saveCheckpoint || resolutions.size) {
    Object.defineProperty(globalThis, "__polymerActiveEmulator", {
      value: Object.freeze({
        actions,
        resolutions,
        controllerReceiver,
        onControllerChanged,
        pauseReceiver,
        onPauseResume,
        stateSaveReceiver,
        onStateSave,
        stateResumeReceiver,
        onStateResume,
        quitReceiver,
        onQuit,
        discReceiver,
        onDiscChange,
        saveCheckpointReceiver,
        onSaveCheckpoint,
        launchSet: discs,
        disc: { index: initialDiscIndex },
        saveStateDirectory: args.saveStates.directory,
        launch: Object.freeze({
          console: args.console,
          userConfiguration: args.userConfiguration,
        }),
        configuration,
      }),
      configurable: false,
      enumerable: false,
      writable: false,
    });
  }

  const scripts = (result?.hooks?.scripts ?? []).map((entry) => {
    if (typeof entry === "function") return `(${entry})(Hook);`;
    const { script, channel: scriptChannel, ...kwargs } = entry ?? {};
    const channel = __polymerChannels.id(scriptChannel);
    if (typeof script !== "function" || (scriptChannel !== undefined && channel === undefined)) {
      throw new TypeError("a hook script must be a function or { script, channel?, ...kwargs }");
    }
    return `(${script})(Hook, ${channel === undefined ? "undefined" : `Hook.channel(${channel})`}, ${JSON.stringify(kwargs)});`;
  });
  return {
    result: result?.hooks ? { ...result, surfaces, hooks: { ...result.hooks, scripts } } : result,
    dynamicResolution: resolutions.size > 0,
    configuration,
    controllerChanges,
    pauseResume,
    stateSave,
    stateResume,
    quit,
    discChanges,
    initialDiscIndex,
    channels: __polymerChannels.hasChannels(),
    quickResumeAccepted,
    quickResumeScreenshot,
  };
}

async function controllerChanged(inputTopology, previousTopology) {
  const active = globalThis.__polymerActiveEmulator;
  if (active == null) throw new TypeError("plugin does not export onControllerChanged");
  const context = __polymerControllerChange.context(
    inputTopology,
    previousTopology,
    active.configuration,
    __polymerFilesystem.filesystem,
    active.actions,
  );
  const result = typeof active.onControllerChanged === "function"
    ? await Reflect.apply(active.onControllerChanged, active.controllerReceiver, [context])
    : undefined;
  __polymerFilesystem.refreshConfigurations();
  return result?.controllerTopology ?? inputTopology;
}

async function surfaceResolution(index) {
  const size = await globalThis.__polymerActiveEmulator?.resolutions.get(index)?.();
  if (size == null) return null;
  if (!Array.isArray(size) || size.length !== 2 || !size.every(n => Number.isInteger(n) && n > 0 && n <= 4096)) {
    throw new RangeError("Expected a surface resolution of [width, height] in 1..4096");
  }
  return [...size];
}

async function pauseResume(pauseState) {
  const active = globalThis.__polymerActiveEmulator;
  if (active == null || typeof active.onPauseResume !== "function") return;
  const context = __polymerControllerChange.pauseContext(pauseState, active.actions);
  await Reflect.apply(active.onPauseResume, active.pauseReceiver, [context]);
}

async function stateAction(slot, save) {
  const active = globalThis.__polymerActiveEmulator;
  const callback = save ? active?.onStateSave : active?.onStateResume;
  const receiver = save ? active?.stateSaveReceiver : active?.stateResumeReceiver;
  if (typeof callback !== "function") {
    throw new DOMException(
      "emulator does not support this save-state action",
      "NotSupportedError",
    );
  }
  const context = __polymerControllerChange.stateContext(
    slot,
    __polymerFilesystem.filesystem,
    active.saveStateDirectory,
    active.actions,
  );
  await Reflect.apply(callback, receiver, [context]);
}

async function discChange(index) {
  const active = globalThis.__polymerActiveEmulator;
  if (active == null || active.launchSet.length < 2 || typeof active.onDiscChange !== "function") {
    throw new DOMException("emulator does not support disc changes", "NotSupportedError");
  }
  if (!Number.isInteger(index) || index < 0 || index >= active.launchSet.length) {
    throw new RangeError("disc index is outside the launch set");
  }
  if (index === active.disc.index) return;
  await Reflect.apply(active.onDiscChange, active.discReceiver, [Object.freeze({
    actions: active.actions,
    launchSet: active.launchSet,
    index,
    filesystem: __polymerFilesystem.filesystem,
  })]);
}

async function saveCheckpoint(request) {
  const active = globalThis.__polymerActiveEmulator;
  if (active == null || typeof active.onSaveCheckpoint !== "function") return true;
  const ready = await Reflect.apply(
    active.onSaveCheckpoint,
    active.saveCheckpointReceiver,
    [Object.freeze({
      storage: request.storage,
      save: Object.freeze({ ...request.save }),
      changed: Object.freeze(request.changed.map((entry) => Object.freeze({ ...entry }))),
    })],
  );
  if (typeof ready !== "boolean") {
    throw new TypeError("onSaveCheckpoint must return a boolean");
  }
  return ready;
}

async function quit() {
  const active = globalThis.__polymerActiveEmulator;
  if (active == null || typeof active.onQuit !== "function") return null;
  const value = await Reflect.apply(
    active.onQuit,
    active.quitReceiver,
    [__polymerControllerChange.quitContext(active)],
  );
  if (value == null) return null;
  return await __polymerFilesystem.returnedFile(value);
}

function refreshConfigurations() {
  __polymerFilesystem.refreshConfigurations();
}

Object.defineProperty(globalThis, "__polymerEmulator", {
  value: Object.freeze({
    EmulatorNotInstalledError,
    launch,
    controllerChanged,
    surfaceResolution,
    pauseResume,
    stateAction,
    discChange,
    quit,
    saveCheckpoint,
    refreshConfigurations,
  }),
  configurable: false,
  enumerable: false,
  writable: false,
});
