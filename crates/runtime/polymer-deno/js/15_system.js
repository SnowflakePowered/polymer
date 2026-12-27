import { core } from "ext:core/mod.js";
import { op_android_call, op_android_snapshot, op_system_level, op_system_poll, op_window_control } from "ext:core/ops";

const { listenerCount } = core.loadExtScript("ext:deno_web/02_event.js");
const changes = ["systembrightnesschanged", "systemvolumechanged"];

class System extends EventTarget {
  #watchers = new Map();

  get brightness() { return op_system_level(false, undefined); }
  set brightness(value) { this.#write(false, value); }
  get volume() { return op_system_level(true, undefined); }
  set volume(value) { this.#write(true, value); }

  quit() { return op_window_control("close"); }

  addEventListener(type, callback, options) {
    super.addEventListener(type, callback, options);
    if (changes.includes(type) && !this.#watchers.has(type) && listenerCount(this, type)) {
      void this.#watch(type, type === changes[1]);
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
  }

  async #watch(type, volume) {
    const watcher = { level: op_system_level(volume, undefined), revision: 0 };
    this.#watchers.set(type, watcher);
    while (listenerCount(this, type)) {
      const revision = watcher.revision;
      const level = await op_system_poll(volume);
      if (revision === watcher.revision) this.#update(type, watcher, level);
    }
    this.#watchers.delete(type);
  }
}

export const sys = Object.freeze(Object.assign(new System(), globalThis.__polymerSys));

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
    op_android_snapshot("start");
  }

  get applications() {
    return this.#applications ??= Object.freeze(JSON.parse(op_android_snapshot("applications")).map(Object.freeze));
  }

  launchIntent({ packageName, activityName, profileId }, intent) {
    return call("launchIntent", { packageName, activityName, profileId, intent });
  }

  dispatch({ type, detail }) {
    if (type === "applicationschanged") {
      this.#applications = undefined;
      this.dispatchEvent(new Event(type));
    } else {
      this.notifications.dispatchEvent(new CustomEvent(type, { detail }));
    }
  }
}

export const android = sys.osIdentifier.startsWith("android-") ? Object.freeze(new Android()) : undefined;
