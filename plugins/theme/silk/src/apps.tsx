import { createEffect, createSignal, For, onSettled, Show } from "solid-js";
import type { AndroidApi, ApplicationInfo } from "@polymer-fe/frontend";
import { errorMessage } from "@polymer-fe/frontend/format";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import { Effects } from "./effects";
import { Transition } from "./motion";
import { BackButton, Glyph } from "./glyph";
import { Panel, type PanelHost } from "./panels";
import { HomeGestures, type ScrollAxis } from "./gestures";
import "./apps.css";

type Search = (query: string, update: (value: string) => void) => void;
const columns = 5;

function AppLabel(props: { text: string; width: number }) {
  let label!: HTMLDivElement;
  const [text, setText] = createSignal(props.text);
  createEffect(() => [props.text, props.width] as const, ([value]) => {
    setText(value);
    const letters = Array.from(value);
    const fit = () => {
      if (!label.clientWidth || label.scrollWidth <= label.clientWidth || letters.length < 2) return;
      const ratio = (label.clientWidth - label.clientHeight * 0.65) / label.scrollWidth;
      letters.length = Math.max(1, Math.min(letters.length - 1, Math.round(letters.length * ratio)));
      setText(letters.join("").trimEnd() + "…");
      frame = requestAnimationFrame(fit);
    };
    let frame = requestAnimationFrame(fit);
    return () => cancelAnimationFrame(frame);
  });
  return <div ref={label} class="apps-label">{text()}</div>;
}

export class AppDrawer extends Panel {
  private apps: ApplicationInfo[] = [];
  private cursor = 0;
  private first = 0;
  private query = "";
  private rows = 3;
  private cell = 0;
  private effects: Effects;
  private gestures?: HomeGestures;
  private grid!: HTMLDivElement;
  private letters: string[] = [];
  private art = new Transition();
  private page = createSignal({ cell: 0, items: [] as ApplicationInfo[], letters: [] as string[], selected: 0, initial: "", title: "" });
  private message = createSignal("");
  private launching = false;
  private phase: "opening" | "open" | "closing" = "opening";
  private transition?: Animation;

  constructor(context: PanelHost, private android: AndroidApi, private search: Search) {
    super(context, "app-drawer");
    const [page] = this.page, [message] = this.message;
    this.mount(() => {
      onSettled(() => {
        this.gestures = new HomeGestures(this.grid.parentElement!, undefined, vertical => this.beginScroll(vertical));
      });
      return <>
        <div class="sheet-title">
          <BackButton back={() => this.back()} />
          <div class="page-title">{page().title}</div>
          <div class="apps-search" role="button" aria-label="Search apps" onClick={() => this.openSearch()}>
            <Glyph name="playcircle" /><Glyph name="search" />
          </div>
        </div>
        <div class="apps-list">
          <div class="apps-viewport"><div class="apps-grid" ref={el => this.grid = el}>
            <For each={page().items} keyed={false}>{(app, i) =>
              <div class="apps-item" data-active={page().selected === i ? "" : undefined}
                role="button" aria-label={app().label} onClick={() => void this.launch(this.first + i)}>
                <div class="apps-icon"><img src={app().icon} /></div>
                <AppLabel text={app().label} width={page().cell} />
              </div>
            }</For>
          </div></div>
          <div class="apps-index" onPointerDown={event => {
            event.currentTarget.setPointerCapture(event.pointerId);
            this.scrub(event);
          }} onPointerMove={event => { if (event.currentTarget.hasPointerCapture(event.pointerId)) this.scrub(event); }}>
            <For each={page().letters}>{letter =>
              <div data-active={letter === page().initial ? "" : undefined} onClick={() => this.jump(letter)}>{letter}</div>
            }</For>
          </div>
        </div>
        <Show when={message() || !page().items.length}><div class="apps-empty">{message() || "No apps found"}</div></Show>
      </>;
    });
    this.effects = new Effects(context.theme, this.node);
    this.resize();
    this.refresh();
    this.animateDrawer();
    android.addEventListener("applicationschanged", this.refresh);
    window.addEventListener("resize", this.resize);
    this.node.addEventListener("wheel", event => this.scroll(Math.sign(event.deltaY)));
  }

  private animateDrawer() {
    const finish = () => {
      if (this.phase === "closing") return this.close();
      this.transition?.cancel();
      this.transition = undefined;
      this.phase = "open";
      this.show();
    };
    if (this.context.theme.settings.animation_speed === "NONE") return finish();
    if (this.transition?.playState === "running") {
      this.transition.reverse();
      return;
    }
    const hidden = { transform: "translateY(100%)", opacity: 0 };
    const visible = { transform: "translateY(0%)", opacity: 1 };
    this.transition = this.node.animate(this.phase === "opening" ? [hidden, visible] : [visible, hidden], {
      duration: 400, easing: "cubic-bezier(0.4, 0, 0.2, 1)", fill: "both",
    });
    this.transition.onfinish = finish;
  }

  private beginScroll(vertical: boolean): ScrollAxis | undefined {
    if (this.phase !== "open" || !vertical || this.apps.length <= this.rows * columns) return;
    const step = (this.cell + 30) * parseFloat(this.node.style.fontSize);
    this.effects.select(undefined, 1);
    this.grid.style.willChange = "transform";
    const axis: ScrollAxis = {
      vertical, position: this.first / columns * step, page: 0, snap: step,
      limit: (Math.ceil(this.apps.length / columns) - this.rows) * step,
      draw: done => {
        if (done) this.grid.style.willChange = "";
        const row = done ? Math.round(axis.position / step) : Math.floor(axis.position / step);
        this.grid.style.transform = done ? "" : "translateY(" + (row * step - axis.position) + "px)";
        if (!done && row * columns === this.first) return;
        this.first = row * columns;
        this.cursor = Math.min(this.apps.length - 1, Math.max(this.first, Math.min(this.first + columns * this.rows - 1, this.cursor)));
        this.show(!done);
      },
    };
    return axis;
  }

  private scrub(event: PointerEvent) {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const i = Math.floor((event.clientY - rect.top) * this.letters.length / rect.height);
    if (this.letters[i]) this.jump(this.letters[i]);
  }

  private resize = () => {
    this.gestures?.stop();
    const unit = Math.min(this.screen.width / 640, this.screen.height / 360);
    const w = this.screen.width / unit, h = this.screen.height / unit;
    const margin = Math.max(24, Math.min(80, w * 0.075));
    const cell = Math.min((w - 28 - 2 * margin) / columns, 120, Math.max(48, (h - 84) / 3.25 - 30));
    this.cell = cell;
    this.rows = Math.max(1, Math.floor((h - 68) / (cell + 30)));
    this.node.style.fontSize = unit + "px";
    this.node.style.setProperty("--cell", cell + "em");
    this.show();
  };

  private refresh = () => {
    this.gestures?.stop();
    this.message[1]("");
    const current = this.apps[this.cursor];
    const query = this.query.trim().toLocaleLowerCase();
    this.apps = this.android.applications.filter(app => app.label.toLocaleLowerCase().includes(query))
      .sort((a, b) => a.label.localeCompare(b.label));
    this.letters = [...new Set(this.apps.map(app => this.initial(app)))];
    this.cursor = Math.max(0, this.apps.findIndex(app => app.activityName === current?.activityName
      && app.packageName === current.packageName && app.profileId === current.profileId));
    this.show();
  };

  private openSearch() {
    if (this.phase === "closing") return;
    this.screen.play("silk_open_search");
    this.search(this.query, text => {
      this.query = text;
      this.cursor = -1;
      this.refresh();
    });
  }

  private show(scrolling = false) {
    const row = Math.floor(this.cursor / columns);
    const top = Math.max(0, Math.min(row, Math.ceil(this.apps.length / columns) - this.rows));
    this.first = Math.max(row - this.rows + 1, Math.min(top, Math.floor(this.first / columns))) * columns;
    const unit = parseFloat(this.node.style.fontSize), selected = this.cursor - this.first;
    const x = this.screen.width / 2 + ((selected % columns - 2) * this.cell - 14) * unit;
    const y = (70 + this.cell / 2 + Math.floor(selected / columns) * (this.cell + 30)) * unit;
    if (!scrolling && this.phase === "open") this.effects.select(this.apps.length ? [x, y, this.cell * 0.46 * unit] : undefined, unit);
    this.page[1]({ cell: this.cell, items: this.apps.slice(this.first, this.first + columns * (this.rows + 1)), letters: this.letters,
      selected: scrolling ? -1 : selected, initial: this.initial(this.apps[this.cursor]), title: this.query || "All apps" });
  }

  private initial(app?: ApplicationInfo) {
    return app?.label.trim().charAt(0).toLocaleUpperCase() || "#";
  }

  private jump(letter: string) {
    this.gestures?.stop();
    const index = this.apps.findIndex(app => this.initial(app) === letter);
    if (index < 0 || index === this.cursor) return;
    this.first = index - index % columns;
    this.select(index);
  }

  private scroll(delta: number) {
    this.gestures?.stop();
    this.first = Math.max(0, Math.min(this.first + columns * delta,
      (Math.ceil(this.apps.length / columns) - this.rows) * columns));
    this.select(Math.min(this.first + columns * this.rows - 1, Math.max(this.first, this.cursor)));
  }

  private select(index: number) {
    if (!this.apps.length) return;
    index = Math.max(0, Math.min(index, this.apps.length - 1));
    const previous = this.cursor - this.first;
    if (index !== this.cursor) this.screen.feedback?.("navigate");
    this.cursor = index;
    this.message[1]("");
    this.show();
    const next = this.cursor - this.first;
    if (next === previous || this.context.theme.settings.animation_speed === "NONE") return;
    const icons = this.node.querySelectorAll<HTMLElement>(".apps-icon img");
    const theme = this.context.theme;
    const ratio = theme.number("hover_scale", 1, 0.5) / theme.number("icon_scale", 0.87, 0.5);
    if (ratio === 1) return;
    for (const icon of icons) icon.style.transform = "";
    this.art.run(1500, 0.5, t => {
      if (icons[next]) icons[next].style.transform = "scale(" + (t + (1 - t) / ratio) + ")";
      if (icons[previous]) icons[previous].style.transform = "scale(" + (t + (1 - t) * ratio) + ")";
    });
  }

  private async launch(index: number) {
    const app = this.apps[index];
    if (!app || this.launching || this.phase === "closing") return;
    this.select(index);
    this.launching = true;
    this.screen.feedback?.("select");
    try {
      await this.android.launchIntent(app);
    } catch (error) {
      this.message[1](errorMessage(error));
    } finally {
      this.launching = false;
    }
  }

  private back() {
    if (this.phase === "closing") return;
    this.screen.feedback?.("back");
    if (!this.query) {
      this.phase = "closing";
      this.effects.select(undefined, 1);
      this.gestures?.stop();
      return this.animateDrawer();
    }
    this.query = "";
    this.refresh();
  }

  protected handle(action: InputAction) {
    if (this.phase === "closing") return true;
    this.gestures?.stop();
    if (action.type === "back") this.back();
    else if (action.type === "activate") void this.launch(this.cursor);
    else if (action.type === "confirm" || action.type === "details") this.openSearch();
    else if (action.type === "previous" || action.type === "next") this.scroll(action.type === "next" ? this.rows : -this.rows);
    else if (action.type === "move" && action.direction) this.select(this.cursor + ({ left: -1, right: 1, up: -columns, down: columns })[action.direction]);
    return true;
  }

  override close() {
    this.transition?.cancel();
    this.gestures?.dispose();
    this.art.stop();
    this.effects.dispose();
    window.removeEventListener("resize", this.resize);
    this.android.removeEventListener("applicationschanged", this.refresh);
    super.close();
  }
}
