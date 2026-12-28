import { registerFileSystemHandle, registerSurface } from "./00_infra.js";
import { createScraping } from "./01_scraping.js";
import { createPlugin } from "./02_plugin.js";
import { createConfiguration } from "./03_configuration.js";
import { createInput } from "./04_input.js";
import { createEmulator } from "./06_emulator.js";
import { createConsoleStorage } from "./08_consolestorage.js";
import { createControllers } from "./07_controllers.js";
import { createLibrary } from "./09_library.js";
import { createJobs } from "./10_jobs.js";
import { createShaders } from "./11_shaders.js";
import { createCredentials } from "./12_credentials.js";
import { createChrome } from "./13_chrome.js";
import { createGlsl, glslModuleId } from "./14_glsl.js";
import { android, sys } from "./15_system.js";
import { op_controller_api_snapshot, op_machine, op_polymer_next_notification, op_window_control } from "ext:core/ops";

const scraping = createScraping();
const plugin = createPlugin();
const configuration = createConfiguration(plugin.Plugin);
const initialControllerApi = op_controller_api_snapshot();
const input = createInput();
const controllers = createControllers(initialControllerApi.controllers);
const emulator = createEmulator();
const library = createLibrary(plugin.Plugin);
const consolestorage = createConsoleStorage(library);
const jobs = createJobs();
const shaders = createShaders();
const credentials = createCredentials();
const chrome = createChrome();
const glsl = createGlsl();

const Polymer = Object.freeze({
  meta: { debug: false },
  input: input.polymerInput,
  controllers: controllers.controllers,
  plugin: plugin.Plugin,
  scraping: scraping.Scraping,
  configuration,
  emulator: emulator.Emulator,
  consolestorage: consolestorage.ConsoleStorage,
  library: library.Library,
  jobs: jobs.Jobs,
  shaders,
  glsl,
  credentials: credentials.Credentials,
  chrome,
  sys,
  ...(android ? { android } : {}),
  machine: (id) => op_machine(String(id)),
});

function dispatch(event) {
  switch (event?.type) {
    case "systemStatusChanged":
      void sys.refreshStatus(event.detail.network);
      break;
    case "systemLevelChanged":
      void sys.refresh(event.detail);
      break;
    case "android":
      android.dispatch(event.detail);
      break;
    case "openRequested":
      scraping.request(event.detail);
      break;
    case "dropActiveChanged":
      scraping.setDropActive(event.detail);
      break;
    case "inputConfigurationChanged":
      break;
    case "inputConfigurationSettled":
      break;
    case "emulatorInstance":
      emulator.dispatch(event.detail);
      break;
    case "controllerApiStateChanged":
      controllers.setState(event.detail);
      break;
    case "inputChanged":
      input.polymerInput.inputChanged(event.detail);
      break;
    case "gameSaved":
      consolestorage.gameSaved(event.detail);
      break;
    case "pluginEvent":
      plugin.dispatch(event.detail);
      break;
    case "pluginPackagesChanged":
      plugin.packagesChanged();
      break;
    case "jobChanged":
      jobs.changed(event.detail);
      break;
    case "libraryContentChanged":
      library.contentChanged(event.detail);
      break;
    case "libraryMetadataChanged":
      library.metadataChanged(event.detail);
      break;
    case "librarySourcesChanged":
      library.sourcesChanged(event.detail);
      break;
    case "credentialsChanged":
      credentials.changed();
      break;
    default:
      throw new TypeError(`Unknown Polymer event '${event?.type}'`);
  }
}

async function receiveNotifications() {
  while (true) {
    const notification = await op_polymer_next_notification();
    if (notification === null) return;
    dispatch(notification);
  }
}

Object.defineProperty(globalThis, "Polymer", {
  value: Polymer,
  enumerable: true,
  configurable: false,
  writable: false,
});

const windowControl = (control) => () => op_window_control(control);
Object.defineProperties(globalThis, {
  minimize: { value: windowControl("minimize"), configurable: true, writable: true },
  toggleMaximize: { value: windowControl("toggle-maximize"), configurable: true, writable: true },
  close: { value: windowControl("close"), configurable: true, writable: true },
  startDragging: { value: windowControl("drag"), configurable: true, writable: true },
});

Object.defineProperty(globalThis, "__polymerApi", {
  value: Object.freeze({ registerFileSystemHandle, registerSurface, glslModuleId }),
  enumerable: false,
  configurable: false,
  writable: false,
});

void receiveNotifications();
