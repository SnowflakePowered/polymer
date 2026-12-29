import { core } from "ext:core/mod.js";
import { op_android_call, op_android_snapshot, op_system_level, op_system_read, op_system_status_watch, op_system_watch, op_window_control } from "ext:core/ops";

const { listenerCount, setEventTargetData } = core.loadExtScript("ext:deno_web/02_event.js");
const changes = ["systembrightnesschanged", "systemvolumechanged"];
const statusEvents = ["systembatterychanged", "systemnetworkchanged"];

class System extends EventTarget {
  #watchers = new Map();

  get brightness() { return this.#watchers.get(changes[0])?.level ?? op_system_level(false, undefined); }
  set brightness(value) { this.#write(false, value); }
  get volume() { return this.#watchers.get(changes[1])?.level ?? op_system_level(true, undefined); }
  set volume(value) { this.#write(true, value); }

  quit() { return op_window_control("close"); }

  addEventListener(type, callback, options) {
    super.addEventListener(type, callback, options);
    if (this.#watchers.has(type) || !listenerCount(this, type)) return;
    if (statusEvents.includes(type)) {
      const network = type === statusEvents[1];
      this.#watchers.set(type, { network, revision: 0 });
      op_system_status_watch(network, true);
      void this.refreshStatus(network);
    } else if (changes.includes(type)) {
      const volume = type === changes[1];
      const watcher = { volume, revision: 0 };
      this.#watchers.set(type, watcher);
      this.#bind(watcher);
      watcher.level = op_system_level(volume, undefined);
    }
  }

  removeEventListener(type, callback, options) {
    super.removeEventListener(type, callback, options);
    this.#release(type);
  }

  #release(type) {
    const watcher = this.#watchers.get(type);
    if (!watcher || listenerCount(this, type)) return;
    this.#watchers.delete(type);
    if (statusEvents.includes(type)) {
      op_system_status_watch(watcher.network, false);
      return;
    }
    clearInterval(watcher.timer);
    op_system_watch(watcher.volume, false);
  }

  async refreshStatus(network) {
    const type = statusEvents[Number(network)];
    const watcher = this.#watchers.get(type);
    if (!watcher) return;
    const revision = ++watcher.revision;
    const detail = await (network ? this.network() : this.battery());
    if (this.#watchers.get(type) !== watcher || revision !== watcher.revision) return;
    const encoded = JSON.stringify(detail);
    if (watcher.previous === encoded) return;
    watcher.previous = encoded;
    if (revision === 1) return;
    this.dispatchEvent(new CustomEvent(type, { detail }));
    this.#release(type);
  }

  #bind(watcher) {
    clearInterval(watcher.timer);
    if (!op_system_watch(watcher.volume, true)) {
      watcher.timer = setInterval(() => this.refresh(watcher), 5000);
    }
  }

  #write(volume, value) {
    if (!Number.isFinite(value) || value < 0 || value > 1) {
      throw new RangeError("Expected a level between 0 and 1");
    }
    const level = op_system_level(volume, value);
    const type = changes[Number(volume)];
    const watcher = this.#watchers.get(type);
    if (watcher) {
      watcher.revision++;
      this.#update(type, watcher, level);
    }
  }

  #update(type, watcher, level) {
    if (level === watcher.level) return;
    watcher.level = level;
    this.dispatchEvent(new CustomEvent(type, { detail: level }));
    this.#release(type);
  }

  async refresh({ volume, rebind }) {
    const type = changes[Number(volume)];
    const watcher = this.#watchers.get(type);
    if (!watcher) return;
    if (rebind) this.#bind(watcher);
    if (watcher.reading) {
      watcher.pending = true;
      return;
    }
    watcher.reading = true;
    do {
      watcher.pending = false;
      const revision = watcher.revision;
      const level = await op_system_read(volume);
      if (this.#watchers.get(type) !== watcher) return;
      if (revision === watcher.revision) this.#update(type, watcher, level);
    } while (watcher.pending);
    watcher.reading = false;
  }
}

export const sys = Object.assign(new System(), globalThis.__polymerSys);
setEventTargetData(sys);
Object.freeze(sys);

async function call(method, args = {}) {
  return JSON.parse(await op_android_call(method, JSON.stringify(args))) ?? undefined;
}

class Notifications extends EventTarget {
  get accessGranted() { return JSON.parse(op_android_snapshot("accessGranted")); }
  get connected() { return JSON.parse(op_android_snapshot("connected")); }
  requestAccess() { return call("requestAccess"); }
  getActiveNotifications() { return call("getActiveNotifications"); }
  cancelNotification(key) { return call("cancelNotification", { key }); }
  cancelAllNotifications() { return call("cancelAllNotifications"); }
  snoozeNotification(key, durationMs) { return call("snoozeNotification", { key, durationMs }); }
  openNotification(key) { return call("openNotification", { key }); }
  invokeAction(key, index) { return call("invokeAction", { key, index }); }
}

class Android extends EventTarget {
  #applications;
  notifications = new Notifications();

  constructor() {
    super();
    setEventTargetData(this);
    op_android_snapshot("start");
  }

  get applications() {
    return this.#applications ??= Object.freeze(JSON.parse(op_android_snapshot("applications")).map(Object.freeze));
  }

  launchIntent({ packageName, activityName, profileId }, intent) {
    return call("launchIntent", { packageName, activityName, profileId, intent });
  }

  showAppInfo({ packageName, activityName, profileId }) {
    return call("showAppInfo", { packageName, activityName, profileId });
  }

  get radios() { return JSON.parse(op_android_snapshot("radios")); }
  openRadioSettings(radio) { return call("openRadioSettings", { radio }); }

  addEventListener(type, listener, options) {
    super.addEventListener(type, listener, options);
    if (type === "backbutton" && listenerCount(this, type)) op_android_snapshot("watchBack");
  }

  removeEventListener(type, listener, options) {
    super.removeEventListener(type, listener, options);
    if (type === "backbutton" && !listenerCount(this, type)) op_android_snapshot("unwatchBack");
  }

  dispatch({ type, detail }) {
    if (type === "applicationschanged") {
      this.#applications = undefined;
      this.dispatchEvent(new Event(type));
    } else if (type === "focus" || type === "blur") {
      this.dispatchEvent(new Event(type));
    } else if (type === "backbutton") {
      this.dispatchEvent(new CustomEvent(type, { detail }));
    } else {
      this.notifications.dispatchEvent(new CustomEvent(type, { detail }));
    }
  }
}

export const android = sys.osIdentifier.startsWith("android-") ? Object.freeze(new Android()) : undefined;
