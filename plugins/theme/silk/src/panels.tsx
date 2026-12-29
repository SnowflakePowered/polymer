import { createEffect, createSignal, For, onSettled, Show } from "solid-js";
import { render, type JSX } from "@solidjs/web";
import { Motion } from "solid-motion";
import type { LaunchDownload } from "@polymer-fe/frontend/launch";
import { type Activity, JobCard, Meter } from "./activity";
import type { InputAction, NavigationRouter } from "@polymer-fe/frontend/navigation";
import type { Job } from "@polymer-fe/frontend";
import { JobRegistry } from "@polymer-fe/frontend/jobs";
import { Overlay, type MenuStyle, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Cocoon } from "./theme";
import { Glyph, Hint } from "./glyph";
import { Clock } from "./status";
import { Transition } from "./motion";
import { QuickSettings } from "./quick-settings";
import { errorMessage } from "@polymer-fe/frontend/format";
import { Swipe } from "./swipe";
import "./panels.css";

export type PanelHost = {
  screen: ShellScreen; style: MenuStyle; router: NavigationRouter; host: HTMLElement; theme: Cocoon;
  closed(): void;
};

export abstract class Panel extends Overlay {
  constructor(protected context: PanelHost, name: string) {
    super(context.screen, context.style, context.router, context.host, context.closed);
    this.node.className = "silk-menu " + name;
    this.node.style.cssText = "font-size:" + Math.min(this.screen.width / 640, this.screen.height / 360) + "px";
    context.theme.apply(this.node);
  }

  private dispose?: () => void;

  protected mount(view: () => JSX.Element) {
    this.dispose = render(view, this.node);
  }

  override close() {
    this.dispose?.();
    super.close();
  }
}

const stages = { preparing: "Preparing emulator", downloading: "Downloading emulator", extracting: "Extracting emulator" };

export class LaunchProgress extends Panel {
  private progress = createSignal<LaunchDownload>();

  constructor(context: PanelHost) {
    super({ ...context, closed: () => {} }, "launch-progress");
    const [progress] = this.progress;
    const [failed, setFailed] = createSignal<string>();
    this.mount(() => <Show when={progress()}>{job =>
      <Motion.div class="launch-card" initial={context.theme.settings.animation_speed === "NONE" ? false : { opacity: 0, transform: "scale(0.9)" }}
        animate={{ opacity: 1, transform: "scale(1)" }} transition={{ duration: 0.18 }}>
        <div class="launch-icon">
          <Show when={job().icon && failed() !== job().icon} fallback={<Glyph name="download" theme={context.theme} />}>
            <img src={job().icon!} onError={() => setFailed(job().icon ?? undefined)} />
          </Show>
        </div>
        <div class="launch-details">
          <div class="primary">{job().name}</div>
          <Meter class="launch-meter" status={{ message: stages[job().stage], completed: job().percent, total: job().percent === null ? null : 100 }} />
        </div>
      </Motion.div>
    }</Show>);
  }

  update(progress: LaunchDownload) { this.progress[1]({ ...progress }); }
  protected handle() { return true; }
}

type Notice = {
  id: string; title: string; message: string; icon?: string | null; symbol: string;
  job?: Job; clearable: boolean; open?(): Promise<void>;
};

export class Notifications extends Panel {
  private readonly registry = JobRegistry.shared();
  private clearing = false;
  private closing = false;
  private readonly motion = new Transition();
  private readonly clock: HTMLElement | null;
  private panel!: HTMLDivElement;
  private page = createSignal({ clear: false, message: "", cursor: 0, rows: [] as Notice[] });
  private notices: Notice[] = [];
  private quick: QuickSettings;
  private items: Job[] = [];
  private cursor = 0;
  private message = "Loading notifications…";
  private release: () => void;
  private changed = () => {
    this.message = "No notifications";
    if (!this.clearing) this.update();
  };

  private update() {
    const all = this.registry.list;
    const byId = new Map(all.map(job => [job.id, job]));
    const transfers: Job[] = [];
    const covered = new Set<string>();
    const children = new Map<string, Job>();
    for (const job of all) {
      if (!this.active(job)) continue;
      if (job.parent) children.set(job.parent, job);
      if (job.kind !== "download" && job.kind !== "extract") continue;
      let title = job.title;
      let task: Job | undefined = job;
      while (task && !covered.has(task.id)) {
        covered.add(task.id);
        if (task.kind === "plugin") title = task.title.replace(/^Installing /, "");
        task = task.parent ? byId.get(task.parent) : undefined;
      }
      const message = job.state === "running" ? (job.kind === "download" ? "Downloading" : "Extracting") : job.state;
      transfers.push({ ...job, title, message });
    }
    const rows = all.filter(job => {
      if (covered.has(job.id) || job.parent && (byId.has(job.parent) || job.state === "completed")) return false;
      const transient = job.kind === "extract" || job.kind === "plugin" && !job.title.startsWith("Installing ")
        || job.kind === "download" && (job.params as { transient?: boolean } | null)?.transient;
      return !transient || this.active(job) || job.state === "failed";
    });
    this.items = transfers.concat(rows.map(job => {
      if (job.kind === "plugin" && job.state === "completed") return { ...job, title: job.title.replace(/^Installing /, ""), message: "Installed" };
      const child = children.get(job.id);
      return child ? { ...job, message: child.message ?? child.title, completed: child.completed, total: child.total } : job;
    }));
    this.render();
  }

  constructor(context: PanelHost, clock24: boolean, private activity: Activity, controllers: () => void) {
    super(context, "notifications");
    this.quick = new QuickSettings(this.screen, () => { this.close(); controllers(); }, error => this.report(error));
    this.clock = context.host.querySelector(".silk .bar .clock");
    this.node.addEventListener("click", event => { if (event.target === this.node) this.collapse(); });
    this.node.addEventListener("wheel", event => this.move(Math.sign((event as WheelEvent).deltaY)));
    new Swipe(this.node, (_, dy) => this.move(-Math.sign(dy)), 42 * parseFloat(this.node.style.fontSize));
    const [page] = this.page;
    this.mount(() => {
      createEffect(activity.notifications, () => this.render());
      onSettled(() => this.resize(false));
      return <div class="notice-panel" ref={el => this.panel = el}>
        <Clock theme={context.theme} clock24={clock24} count={activity.count()} open={() => this.collapse()} />
        <div class="notice-body">
          <this.quick.View />
          <div class="notice-header">
            <div class="notice-title">Notifications</div>
            <Show when={page().clear}>
              <div class="notice-clear" role="button" onClick={() => void this.clear()}>
                <Hint name="Y" /><div class="primary">Clear all</div>
              </div>
            </Show>
          </div>
          <For each={page().rows} keyed={false} fallback={
            <div class="notice-empty"><Glyph name="grub" theme={context.theme} /><div class="notice-title">{page().message}</div></div>
          }>{(row, i) =>
            <JobCard title={row().title} active={this.quick.selected() < 0 && page().cursor === i}
              dismiss={() => void this.activate(row())} icon={row().icon} symbol={row().symbol}
              clear={row().open && row().clearable ? () => void this.cancel(row()) : undefined}
              message={row().message} progress={row().job && this.progress(row().job!)} />
          }</For>
        </div>
      </div>;
    });
    this.registry.addEventListener("change", this.changed);
    this.release = this.registry.retain();
    this.update();
  }

  private resize(closing: boolean) {
    const unit = parseFloat(this.node.style.fontSize);
    const anchor = this.clock?.getBoundingClientRect();
    const collapsed = anchor?.height || 48 * unit;
    const bottom = this.context.theme.settings.dock_on_top === true;
    const edge = anchor?.height ? (bottom ? this.screen.height - anchor.bottom : anchor.top) : 10 * unit;
    const from = closing ? this.panel.getBoundingClientRect().height : collapsed;
    const to = closing ? collapsed : this.screen.height - edge - 16 * unit;
    if (closing) {
      this.panel.setAttribute("data-closing", "");
      if (anchor?.width) this.panel.style.width = anchor.width + "px";
    } else {
      this.panel.toggleAttribute("data-bottom", bottom);
      this.panel.style.setProperty("--edge", edge + "px");
      if (this.clock && anchor?.width) {
        this.panel.style.right = this.screen.width - anchor.right + "px";
        this.clock.style.visibility = "hidden";
      }
    }
    const force = this.context.theme.settings.animation_speed === "NONE" ? 0 : 1500;
    this.motion.run(force, 0.8, (t, elapsed) => {
      if (elapsed === Infinity && closing) return this.close();
      this.panel.style.height = elapsed === Infinity ? "" : from + (to - from) * t + "px";
    });
  }

  private collapse() {
    if (this.closing) return;
    this.closing = true;
    this.screen.feedback?.("back");
    this.resize(true);
  }

  override close() {
    this.motion.stop();
    if (this.clock) this.clock.style.visibility = "";
    this.registry.removeEventListener("change", this.changed);
    this.release();
    super.close();
  }

  protected handle(action: InputAction) {
    if (this.closing) return true;
    if (["back", "next", "pause"].includes(action.type)) this.collapse();
    else if (this.quick.handle(action, this.cursor === 0)) return true;
    else if (action.type === "activate") void this.activate(this.notices[this.cursor]);
    else if (action.type === "details") void this.cancel(this.notices[this.cursor]);
    else if (action.type === "option") void this.clear();
    else if (action.type === "move") this.move(action.direction === "up" ? -1 : 1);
    return true;
  }

  private move(delta: number) {
    const next = this.cursor + delta;
    if (next === this.cursor || !this.notices[next]) return;
    this.cursor = next;
    this.screen.feedback?.("navigate");
    this.render();
  }

  private active(job: Job) {
    return JobRegistry.active(job) || JobRegistry.pending(job);
  }

  private report(error: unknown) {
    this.activity.announce("notification-error", "Notifications", errorMessage(error), true);
  }

  private async activate(row?: Notice) {
    if (row?.open) await row.open().catch(error => this.report(error));
    else if (row?.job) await this.dismiss([row.job]);
  }

  private async cancel(row?: Notice) {
    if (!row?.clearable) return;
    if (row.job) return this.dismiss([row.job]);
    await window.Polymer.android?.notifications.cancelNotification(row.id).catch(error => this.report(error));
  }

  private async clear() {
    if (this.notices.some(row => row.open && row.clearable)) {
      await window.Polymer.android?.notifications.cancelAllNotifications().catch(error => this.report(error));
    }
    await this.dismiss(this.items);
  }

  private async dismiss(items: Job[]) {
    if (this.clearing) return;
    const ids = new Set(items.filter(job => !this.active(job)).map(job => job.id));
    if (!ids.size) return;
    this.clearing = true;
    this.render();
    const all = this.registry.list;
    const byId = new Map(all.map(job => [job.id, job]));
    const jobs = all.filter(job => {
      if (this.active(job)) return false;
      let task: Job | undefined = job;
      while (task && !ids.has(task.id)) task = task.parent ? byId.get(task.parent) : undefined;
      return !!task;
    });
    for (const job of jobs) {
      try {
        await this.registry.dismiss(job.id);
      } catch (error) {
        console.warn("silk: dismiss notification", error);
      }
    }
    this.clearing = false;
    if (this.node.isConnected) this.update();
  }

  private deviceRows(): Notice[] {
    const api = window.Polymer.android?.notifications;
    if (!api) return [];
    if (!api.accessGranted) return [{
      id: "permission", title: "Device notifications", message: "Tap to grant notification access",
      symbol: "bell", clearable: false, open: () => api.requestAccess(),
    }];
    return this.activity.notifications().map(({ key, packageName, clearable, notification: info }) => ({
      id: key, title: info.title || packageName, message: info.text || info.bigText || info.subText || "",
      icon: info.largeIcon ?? info.smallIcon, symbol: "bell", clearable, open: () => api.openNotification(key),
    }));
  }

  private render() {
    const selected = this.notices[this.cursor]?.id;
    const jobs = this.items.map(job => ({
      id: job.id, job, title: job.title, message: job.error ?? job.message ?? job.state,
      icon: job.icon, symbol: job.state === "completed" ? "check" : "download", clearable: !this.active(job),
    }));
    this.notices = [...jobs.filter(row => !row.clearable), ...this.deviceRows(), ...jobs.filter(row => row.clearable)];
    const index = this.notices.findIndex(row => row.id === selected);
    if (index >= 0) this.cursor = index;
    const canClear = !this.clearing && this.notices.some(row => row.clearable);
    const controls = (window.Polymer.android ? 60 : 0) + (window.Polymer.sys.brightness != null ? 40 : 0);
    const count = Math.max(1, Math.floor((this.screen.height / parseFloat(this.node.style.fontSize) - 126 - controls) / 70));
    this.cursor = Math.max(0, Math.min(this.cursor, this.notices.length - 1));
    const first = Math.max(0, this.cursor - count + 1);
    this.page[1]({ clear: canClear, message: this.message, cursor: this.cursor - first, rows: this.notices.slice(first, first + count) });
  }

  private progress(job: Job) {
    if (!this.active(job) || !job.total && !["download", "plugin", "extract"].includes(job.kind)) return;
    return { message: job.message ?? job.state, completed: job.completed, total: job.total };
  }
}
