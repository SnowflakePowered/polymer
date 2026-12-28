import { createSignal, For, onSettled, Show } from "solid-js";
import { render, type JSX } from "@solidjs/web";
import { Motion } from "solid-motion";
import type { LaunchDownload } from "@polymer-fe/frontend/launch";
import { JobCard, Meter } from "./activity";
import type { InputAction, NavigationRouter } from "@polymer-fe/frontend/navigation";
import type { Job } from "@polymer-fe/frontend";
import { JobRegistry } from "@polymer-fe/frontend/jobs";
import { Overlay, type MenuStyle, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Cocoon } from "./theme";
import { Glyph, Hint } from "./glyph";
import { Clock } from "./status";
import { Transition } from "./motion";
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

export class Notifications extends Panel {
  private readonly registry = JobRegistry.shared();
  private clearing = false;
  private closing = false;
  private readonly motion = new Transition();
  private readonly clock: HTMLElement | null;
  private panel!: HTMLDivElement;
  private page = createSignal({ clear: false, message: "", cursor: 0, jobs: [] as Job[] });
  private items: Job[] = [];
  private cursor = 0;
  private message = "Loading notifications…";
  private release: () => void;
  private changed = () => {
    this.message = "No notifications";
    if (!this.clearing) this.update();
  };

  private update() {
    const selected = this.items[this.cursor]?.id;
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
    const index = this.items.findIndex(job => job.id === selected);
    if (index >= 0) this.cursor = index;
    this.render();
  }

  constructor(context: PanelHost, clock24: boolean) {
    super(context, "notifications");
    this.clock = context.host.querySelector(".silk .bar .clock");
    this.node.addEventListener("click", event => { if (event.target === this.node) this.collapse(); });
    this.node.addEventListener("wheel", event => this.move(Math.sign((event as WheelEvent).deltaY)));
    const [page] = this.page;
    this.mount(() => {
      onSettled(() => this.resize(false));
      return <div class="notice-panel" ref={el => this.panel = el}>
        <Clock theme={context.theme} clock24={clock24} open={() => this.collapse()} />
        <div class="notice-header">
          <div class="notice-title">Notifications</div>
          <Show when={page().clear}>
            <div class="notice-clear" role="button" onClick={() => void this.dismiss(this.items)}>
              <Hint name="Y" /><div class="primary">Clear all</div>
            </div>
          </Show>
        </div>
        <For each={page().jobs} keyed={false} fallback={
          <div class="notice-empty"><Glyph name="grub" theme={context.theme} /><div class="notice-title">{page().message}</div></div>
        }>{(job, i) =>
          <JobCard title={job().title} active={page().cursor === i} dismiss={() => void this.dismiss([job()])}
            message={job().error ?? job().message ?? job().state} progress={this.progress(job())} />
        }</For>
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
    const top = anchor?.height ? anchor.top : 10 * unit;
    const from = closing ? this.panel.getBoundingClientRect().height : collapsed;
    const to = closing ? collapsed : this.screen.height - top - 16 * unit;
    if (closing) {
      this.panel.setAttribute("data-closing", "");
      if (anchor?.width) this.panel.style.width = anchor.width + "px";
    } else if (this.clock && anchor?.width) {
      this.panel.style.top = top + "px";
      this.panel.style.right = this.screen.width - anchor.right + "px";
      this.clock.style.visibility = "hidden";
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
    else if (action.type === "activate") void this.dismiss(this.items.slice(this.cursor, this.cursor + 1));
    else if (action.type === "option") void this.dismiss(this.items);
    else if (action.type === "move") this.move(action.direction === "up" ? -1 : 1);
    return true;
  }

  private move(delta: number) {
    const next = this.cursor + delta;
    if (next === this.cursor || !this.items[next]) return;
    this.cursor = next;
    this.screen.feedback?.("navigate");
    this.render();
  }

  private active(job: Job) {
    return JobRegistry.active(job) || JobRegistry.pending(job);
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

  private render() {
    const canClear = !this.clearing && this.items.some(job => !this.active(job));
    const count = Math.max(1, Math.floor((this.screen.height / parseFloat(this.node.style.fontSize) - 126) / 70));
    this.cursor = Math.max(0, Math.min(this.cursor, this.items.length - 1));
    const first = Math.max(0, this.cursor - count + 1);
    this.page[1]({ clear: canClear, message: this.message, cursor: this.cursor - first, jobs: this.items.slice(first, first + count) });
  }

  private progress(job: Job) {
    if (!this.active(job) || !job.total && !["download", "plugin", "extract"].includes(job.kind)) return;
    return { message: job.message ?? job.state, completed: job.completed, total: job.total };
  }
}
