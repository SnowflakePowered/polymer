import type { LaunchInstance } from "./polymer";

export type PauseRelease = () => Promise<void>;

type PauseEntry = {
  leases: number;
  paused: boolean;
  settledAt: number;
  sync?: Promise<void>;
};

const PAUSE_SETTLE_MS = 150;

/**
 * Reference-counted pause leases for UI that takes exclusive control while a game is running.
 * The first lease filters input and requests emulator pause; the final release resumes the
 * emulator and restores input. Emulators pause through toggle hotkeys that drop presses
 * arriving too close together, so state changes are spaced apart and coalesced.
 */
export class PauseRegistry {
  readonly #entries = new WeakMap<LaunchInstance, PauseEntry>();
  static #indicator?: { launch: LaunchInstance; hide(): void };

  static disabled(launch: LaunchInstance) {
    if (launch.state === "closed" || launch.state === "closing" || launch.state === "error") return;
    if (this.#indicator?.launch === launch) return;
    this.#indicator?.hide();
    const pill = document.createElement("div");
    pill.setAttribute("role", "status");
    pill.setAttribute("aria-label", "Pause disabled");
    pill.style.cssText = "position:fixed;top:5%;left:50%;transform:translateX(-50%);z-index:2147483647;pointer-events:none;" +
      "display:flex;align-items:center;justify-content:center;width:3.4em;height:2.1em;border-radius:2em;background:#15181fed;" +
      "box-shadow:0 3px 10px #0004;font-size:" + Math.max(16, Math.min(innerWidth, innerHeight) / 23) + "px";
    pill.innerHTML = '<svg width="1.4em" height="1.4em" viewBox="0 0 24 24" fill="white" aria-hidden="true">' +
      '<path d="M6 4h4v3L7 4H6Zm8 0h4v11l-4-4ZM6 9l4 4v7H6Zm8 8 3 3h-3Z"/>' +
      '<path d="M3 3l18 18" fill="none" stroke="white" stroke-width="2.4" stroke-linecap="round"/></svg>';
    const hide = () => {
      clearTimeout(timer);
      launch.removeEventListener("closed", hide);
      pill.remove();
      this.#indicator = undefined;
    };
    const timer = setTimeout(hide, 2400);
    this.#indicator = { launch, hide };
    launch.addEventListener("closed", hide);
    document.body.append(pill);
  }

  acquire(launch: LaunchInstance): PauseRelease {
    let entry = this.#entries.get(launch);
    if (!entry) {
      entry = { leases: 0, paused: false, settledAt: 0 };
      this.#entries.set(launch, entry);
    }
    entry.leases += 1;
    if (entry.leases === 1) {
      launch.deactivateInput();
      void this.#sync(launch, entry).catch((error) => {
        console.error("Failed to pause emulator", error);
      });
    }
    let release: Promise<void> | undefined;
    return () => {
      release ??= this.#release(launch, entry);
      return release;
    };
  }

  #release(launch: LaunchInstance, entry: PauseEntry): Promise<void> {
    entry.leases = Math.max(0, entry.leases - 1);
    // Route changes dispose one pause surface before mounting the next. Give
    // the replacement surface a turn to acquire its lease before resuming.
    return new Promise((resolve) => setTimeout(resolve, 0))
      .then(() => this.#sync(launch, entry));
  }

  #sync(launch: LaunchInstance, entry: PauseEntry): Promise<void> {
    entry.sync ??= (async () => {
      if (launch.state === "pending" || launch.state === "starting") {
        await launch.ready;
        if (entry.leases > 0) launch.deactivateInput();
      }
      while (entry.paused !== entry.leases > 0) {
        const wait = entry.settledAt - performance.now();
        if (wait > 0) {
          await new Promise((resolve) => setTimeout(resolve, wait));
          continue;
        }
        const pause = entry.leases > 0;
        try {
          await launch.setPauseState(pause ? "pause" : "resume");
        } catch (error) {
          if (!pause) throw error;
          PauseRegistry.disabled(launch);
          return;
        }
        entry.paused = pause;
        entry.settledAt = performance.now() + PAUSE_SETTLE_MS;
      }
    })().finally(() => {
      entry.sync = undefined;
      // Closing the last overlay must restore input even if resume fails.
      if (entry.leases === 0) launch.activateInput();
    });
    return entry.sync;
  }
}
