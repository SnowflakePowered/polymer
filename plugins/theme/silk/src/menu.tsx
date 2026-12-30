import type { InputAction } from "@polymer-fe/frontend/navigation";
import { ThemeMix } from "./mix";
import { Dropdown } from "./dropdown";
import type { PanelHost } from "./panels";
import { android } from "@polymer-fe/frontend/platform";
import { createSignal, flush, For, Show } from "solid-js";
import { render } from "@solidjs/web";
import { Motion } from "solid-motion";
import { PlayerSlots } from "./controllers";
import type { OrderPage } from "@polymer-fe/theme-shell/order";
import { MenuRow, IconSamples } from "./menu-row";
import type { ChromeStyle } from "@polymer-fe/frontend";
import { Color } from "@polymer-fe/theme-shell/color";
import { MenuStyle, type MenuEntry, type MenuPage, type MenuFrame, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import type { Home } from "./home";
import { BackButton, Glyph, Hint } from "./glyph";
import { FocusMotion } from "./motion";
import { MenuMotion } from "./menu-motion";
import { Swipe } from "./swipe";
import font from "./ui/nunito_extrabold.ttf?url";
import type { Cocoon } from "./theme";
import "./menu.css";

export class SilkMenu extends MenuStyle {
  private frame?: MenuFrame;
  private list?: HTMLElement;
  private marker?: { page: MenuPage; node: HTMLElement; motion: FocusMotion; target: number };

  constructor(private display: ShellScreen, private theme: Cocoon, private home: () => Home | null, private context: () => PanelHost) {
    super(display, theme.menu());
    this.hover = !android;
    this.previewRows = 1;
    this.text.font = this.title.font = this.footer.font = "Nunito";
    this.title.size = this.unit * 20;
    this.text.size = this.unit * 16;
    this.footer.size = this.unit * 13;
  }

  private get unit() { return Math.min(this.display.width / 640, this.display.height / 360); }

  override chrome(): ChromeStyle {
    const c = this.theme.palette;
    const selection = Color.hex(Color.lerp(this.selector, this.selectorEnd, 0.5));
    const selectionText = Color.hex(this.selected);
    const glass = String(this.theme.settings.surface_material).toUpperCase() === "GLASS";
    const button = {
      fill: c.tile_background, text: c.text_primary, stroke: c.tile_border,
      focusFill: selection, focusText: selectionText, glow: c.accent_glow, gloss: "#ffffff18",
    };
    return {
      scrim: "#080b1990", surface: c.card_gradient_start, footer: c.card_gradient_end,
      border: c.tile_border, borderWidth: 1, divider: c.divider, shadow: c.drop_shadow,
      rounding: 22, padding: 22, width: 526, align: "start",
      title: { font, size: 22, color: c.text_primary, uppercase: false },
      body: { font, size: 16, color: c.text_primary },
      accent: c.accent_gradient_start, selection, selectionText, focusRing: c.accent_gradient_end,
      button, primary: { ...button, fill: selection, text: selectionText, strong: true },
      buttons: "inset", buttonRounding: 12, buttonOrder: "cancel-first",
      choice: { rounding: 12, marker: false, glow: c.accent_glow, height: 4.5 },
      glass: glass ? { tint: c.card_gradient_start } : undefined,
    };
  }

  override panel(_width: number) {
    const node = document.createElement("div");
    node.className = "silk-menu";
    this.theme.apply(node);
    node.style.fontSize = this.unit + "px";
    return node;
  }

  private layout(page: MenuPage) {
    if (page.horizontal) return "pods";
    if (page.title === "Main menu" || page.title === "Game options" || page.title === "Sort by") return "drawer";
    if (page.title === "Settings") return "settings";
    if ("modal" in page) return "modal";
    if ("tile" in page) return "context";
    return page.text && !page.detail ? "dialog" : "detail";
  }

  visibleRows(page: MenuPage) {
    const h = this.display.height / this.unit;
    switch (this.layout(page)) {
      case "pods": return page.entries.length;
      case "drawer": return Math.floor(h / (page.title === "Sort by" ? 66 : 74));
      case "context": {
        const sliders = page.entries.filter(row => row.kind === "slider").length;
        return Math.max(1, Math.floor((h - 60 - Math.min(sliders, Math.floor((h - 60) / 86)) * 36) / 50));
      }
      case "settings": return Math.floor((h - 68) / 62);
      case "dialog": return Math.max(1, Math.floor(("players" in page ? h * 0.92 - 246 : h - 180) / 58));
      default: {
        const icons = page.title === "Icon settings" || page.title === "Icons & focus";
        const available = ("modal" in page ? h * 0.88 - 12 : h) - 56 - (page.detail && page.text ? Math.max(2, page.text.split("\n").length) * 21 : 0)
          - (icons ? 84 : page.title === "Look & feel" ? 38 : 0);
        const sliders = page.entries.filter(entry => entry.kind === "slider").length;
        if (sliders * 86 > available) return Math.max(1, Math.floor(available / 86));
        return Math.max(1, Math.floor((available - 28 * sliders) / 58));
      }
    }
  }

  override shortcut(page: MenuPage, action: InputAction) {
    if (action.type !== "option") return false;
    if (page instanceof ThemeMix) page.commit();
    else if ("modal" in page) this.frame?.back();
    else if ("tile" in page) {
      const edit = this.frame?.entries.find(entry => entry.label === "Edit");
      if (edit?.kind !== "submenu") return false;
      this.display.feedback?.("select");
      this.frame?.push(edit.open());
    } else return false;
    return true;
  }

  override select(entry: MenuEntry, focus: () => void, commit: () => void) {
    if (entry.kind !== "choice" && !("checked" in entry)) return commit();
    focus();
    const frame = this.frame;
    if (!this.marker || !frame) return commit();
    this.marker.motion.afterFocus(() => {
      if (this.frame === frame && this.list?.isConnected) commit();
    });
  }

  override openChoice(index: number) {
    const frame = this.frame;
    const entry = frame?.entries[index];
    const anchor = frame && this.list?.children[index - frame.first]?.querySelector(".dropdown");
    if (!frame || !anchor || entry?.kind !== "choice" || !entry.choices.length) return false;
    new Dropdown(this.context(), anchor.getBoundingClientRect(), entry, value => frame.choose(index, value));
    return true;
  }

  override mount(host: HTMLElement, initial: MenuFrame) {
    const { page } = initial;
    const layout = this.layout(page);
    const mix = page instanceof ThemeMix ? page : undefined;
    const modal = layout === "modal";
    const context = layout === "context";
    const animate = this.theme.settings.animation_speed !== "NONE";
    const enter = animate && !initial.previous;
    const home = this.home();
    const returning = home?.node.hasAttribute("data-blur");
    const preview = context && home?.preview();
    const dismiss = ["context", "drawer", "pods"].includes(layout);
    home?.node.toggleAttribute("data-blur", dismiss || modal || layout === "dialog");
    home?.node.toggleAttribute("data-lift", context);
    const [frame, setFrame] = createSignal(initial);
    const count = () => frame().visible + (context || modal || layout === "dialog" ? 0 : this.previewRows);
    const rows = () => frame().entries.slice(frame().first, frame().first + count());
    const more = () => frame().first + frame().visible < frame().entries.length;
    const scroll = () => frame().step((more() ? frame().first + frame().visible : frame().first - 1) - frame().cursor);
    const classes = ["silk-menu", layout, page.title === "Sort by" ? "sorting" : "", mix ? "mix" : ""].join(" ").trim();
    let panel!: HTMLDivElement, title!: HTMLDivElement, list!: HTMLDivElement;
    const dispose = render(() => <Motion.div class={classes} ref={el => { panel = el; this.theme.apply(el); }}
      style={{ "font-size": this.unit + "px" }} role={modal ? "dialog" : undefined} aria-modal={modal ? "true" : undefined}
      aria-label={page.title} onClick={event => { if (dismiss && event.target === panel) initial.back(); }}
      initial={modal && enter ? { transform: "scale(0.2)", opacity: 0 } : false}
      animate={modal ? { transform: "scale(1)", opacity: 1 } : {}}
      transition={{ duration: 0.2, opacity: { duration: 0.1 }, ease: [0.4, 0, 0.2, 1] }}>
      <Motion.div class="sheet-title" ref={el => title = el}
        initial={modal && enter ? { opacity: 0 } : false} animate={modal ? { opacity: 1 } : {}}
        transition={{ duration: 0.12, delay: 0.23, ease: [0.4, 0, 0.2, 1] }}>
        {preview && preview.icon}
        <BackButton home={layout === "settings"} back={initial.back} />
        <Show when={frame().page.icon}>{src => <img class="glyph" style={{ "object-fit": "contain" }} src={src()} alt="" />}</Show>
        <span class="page-title">{frame().page.title}{layout === "pods" && " · " + frame().entries[frame().cursor].label}</span>
        {(modal || mix) && <div class="mix-apply" onClick={() => mix ? mix.commit() : initial.back()}><Hint name="Y" /><Glyph name="check" /></div>}
      </Motion.div>
      {"players" in page ? <PlayerSlots players={(frame().page as OrderPage).players}
        status={(frame().page as OrderPage).status} /> :
        <Show when={frame().page.text}>{text => <div class="sheet-message">{text()}</div>}</Show>}
      {(page.title === "Icon settings" || page.title === "Icons & focus") && <IconSamples />}
      <Motion.div class="sheet-list" ref={el => list = el}
        initial={modal && enter ? { opacity: 0 } : false} animate={modal ? { opacity: 1 } : {}}
        transition={{ duration: 0.18, delay: 0.06, ease: [0.4, 0, 0.2, 1] }}>
        <For each={rows()} keyed={false}>{(entry, i) =>
          <MenuRow entry={entry()} index={frame().first + i} frame={frame()} layout={layout} theme={this.theme}
            entrance={modal && enter && !frame().previous ? i : undefined} />
        }</For>
      </Motion.div>
      {mix && <mix.Preview />}
      {layout === "drawer" && <Glyph name="grub" theme={this.theme} />}
      <Show when={layout !== "pods" && (frame().first > 0 || more())}>
        <div class="scroll" data-up={!more() ? "" : undefined} onClick={scroll}>
          <Glyph name={more() ? "overflow_down" : "overflow_up"} theme={this.theme} />
        </div>
      </Show>
    </Motion.div>, host);
    flush();
    this.list = list;
    if (preview && enter) MenuMotion.lift(preview.icon, preview.origin, { title, list }, this.display, this.unit, !!returning);
    new Swipe(list, (_, dy) => {
      const { entries, cursor, step } = frame();
      if (!dy || entries.length < 2) return;
      const distance = Math.max(1, Math.round(Math.abs(dy) / (this.unit * 60)));
      step(Math.max(0, Math.min(entries.length - 1, cursor - Math.sign(dy) * distance)) - cursor);
    }, this.unit * 60);
    const update = (next: MenuFrame) => {
      this.frame = next;
      if (next !== initial) flush(() => setFrame(next));
      const { cursor, first, entries, previous } = next;
      if (animate && previous) Array.from(list.children).forEach((row, i) => {
        const old = previous[first + i], entry = entries[first + i];
        if (old?.label === entry?.label && old && entry) MenuMotion.transition(row, old, entry);
      });
      const selected = list.children[cursor - first] as HTMLElement | undefined;
      if (selected) this.moveMarker(next, selected, layout, list);
    };
    update(initial);
    let sweep = 0;
    if (panel.getAttribute("data-cursor")?.endsWith("ANIMATED")) {
      const tick = (now: number) => {
        if (this.marker) FocusMotion.sweep(this.marker.node, FocusMotion.phase(now));
        sweep = requestAnimationFrame(tick);
      };
      sweep = requestAnimationFrame(tick);
    }
    return { update, dispose: () => {
      cancelAnimationFrame(sweep);
      this.marker?.motion.clear();
      this.marker = this.frame = this.list = undefined;
      dispose();
    } };
  }

  private moveMarker({ page, cursor, first }: MenuFrame, node: HTMLElement, layout: string, list: HTMLElement) {
    if (layout === "pods") return;
    const heights: Record<string, number> = { drawer: page.title === "Sort by" ? 66 : 74, settings: 62, context: 50 };
    const offset = Array.from(list.children).slice(0, cursor - first).reduce((sum, row) => {
      if (row.classList.contains("slider-row")) return sum + 86;
      if (row.classList.contains("palette")) return sum + 96;
      if (row.classList.contains("search")) return sum + 56;
      return sum + (heights[layout] ?? 58);
    }, 0);
    const target = offset * this.unit;
    if (this.marker?.page !== page) {
      this.marker?.motion.clear();
      const motion = new FocusMotion(String(this.theme.settings.animation_speed ?? "FAST"), ([y]) => {
        const marker = this.marker!;
        marker.node.style.setProperty("--travel", y - marker.target + "px");
      });
      this.marker = { page, node, motion, target };
    }
    const marker = this.marker;
    marker.target = target;
    marker.node = node;
    marker.motion.select([target]);
    marker.motion.redraw();
  }
}
