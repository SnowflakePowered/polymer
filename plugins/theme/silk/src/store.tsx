import { Meter } from "./activity";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import { Catalog, Downloads, features, type Listing } from "./catalog";
import { createSignal, For, Match, Show, Switch } from "solid-js";
import { Glyph, Hint } from "./glyph";
import { Panel, type PanelHost } from "./panels";
import { StoreHeader, ShopButton, More, Featured, Categories, Result, Description, sections } from "./storefront";
import { Swipe } from "./swipe";
import "./store.css";

type Actions = {
  current?: string;
  packs: Record<string, string>;
  downloads: Downloads;
  apply(item: Listing): Promise<void>;
  updated(): Promise<void>;
  local(): void;
  search(value: string, change: (query: string) => void): void;
};

export class Store extends Panel {
  private packages = window.Polymer.plugin.packages;
  private data = new Catalog();
  private page: "featured" | "categories" | "list" = "featured";
  private index = 0;
  private section = 0;
  private cursor = 0;
  private details: string[] = [];
  private photo = 0;
  private info = 0;
  private popup?: "filters" | "manage" | "remove";
  private choice = 0;
  private status = "";
  private busy = false;
  private timer = 0;
  private installed = () => void this.load(false);
  private changed = () => {
    if (!this.busy && !this.actions.downloads.pending.size && !this.data.refreshing) this.installed();
  };
  private progress = createSignal<ReadonlyMap<string, import("./activity").Progress>>(new Map());
  private arrow = createSignal<"up" | "down">();
  private updateMeters = () => this.progress[1](new Map(this.actions.downloads.pending));
  private redraw = () => { this.updateMeters(); this.render(); };
  private publish!: (state: ReturnType<Store["snapshot"]>) => void;

  constructor(context: PanelHost, private actions: Actions) {
    super(context, "store");
    this.node.toggleAttribute("data-dark", parseInt(context.theme.palette.card_gradient_start.slice(1, 3), 16) < 128);
    this.packages.addEventListener("change", this.changed);
    actions.downloads.addEventListener("change", this.redraw);
    actions.downloads.addEventListener("progress", this.updateMeters);
    actions.downloads.addEventListener("installed", this.installed);
    this.node.addEventListener("wheel", event => this.move(0, Math.sign((event as WheelEvent).deltaY)));
    new Swipe(this.node, (dx, dy) => {
      if (Math.abs(dx) > Math.abs(dy)) this.move(-Math.sign(dx), 0);
      else this.move(0, -Math.sign(dy));
    });
    this.updateMeters();
    this.mount(() => <this.View />);
    void this.start();
  }

  private async start() {
    this.render();
    const favorites = await localStorage.getItem("silk.favorites");
    if (favorites) this.data.favorites = new Set(JSON.parse(favorites));
    await this.load(false);
    if (this.node.isConnected) await this.load(true);
  }

  private async load(refresh: boolean) {
    await this.data.load(refresh);
    if (this.node.isConnected) this.render();
  }

  override close() {
    clearTimeout(this.timer);
    this.packages.removeEventListener("change", this.changed);
    this.actions.downloads.removeEventListener("change", this.redraw);
    this.actions.downloads.removeEventListener("progress", this.updateMeters);
    this.actions.downloads.removeEventListener("installed", this.installed);
    super.close();
  }

  private get detail() { return this.data.find(this.details.at(-1) ?? ""); }

  private list(section: number) {
    if (section === 5) return this.actions.local();
    if (section < 0) {
      this.section = section === -1 ? 0 : 3;
      return this.render();
    }
    this.section = this.data.category = section;
    this.page = "list";
    this.data.assets = section === 2;
    this.data.query = "";
    this.data.liked = false;
    this.data.filters.clear();
    this.cursor = 0;
    this.render();
    if (section === 4) void this.load(true);
  }

  private search() {
    this.screen.play("silk_open_search");
    if (this.page !== "list") this.list(0);
    this.actions.search(this.data.query, query => {
      this.data.query = query.trim();
      this.cursor = 0;
      this.render();
    });
  }

  private move(dx: number, dy: number) {
    const item = this.detail;
    if (this.popup) this.choice += dy || dx;
    else if (item) {
      this.photo = Math.max(0, Math.min(item.images.length - 1, this.photo + dx));
      if (dy) return this.scrollDetail(dy);
    } else if (this.page === "featured") {
      this.index = Math.max(0, Math.min(this.data.featured.length - 1, this.index + dx));
      if (dy > 0) { this.page = "categories"; this.section = 0; }
    } else if (this.page === "categories") {
      if (!this.section && dy < 0) this.page = "featured";
      this.section = Math.max(0, Math.min(sections.length - 1, this.section + dy));
    } else if (dx) return this.switchType();
    else this.cursor += dy;
    this.screen.play(dx ? "silk_carousel_move" : "navigate");
    this.render();
  }

  private switchType() {
    this.data.assets = !this.data.assets;
    this.data.filters.clear();
    this.cursor = 0;
    this.render();
  }

  private open(item?: Listing) {
    if (!item) return;
    this.details.push(item.id);
    this.info = this.photo = 0;
    this.screen.play("select");
    this.render();
  }

  private leave() {
    if (this.popup) this.popup = undefined;
    else if (this.details.length) {
      this.details.pop();
      this.info = this.details.length ? this.screen.height * 0.62 : 0;
      this.photo = 0;
    } else if (this.page === "list") this.page = "categories";
    else if (this.page === "categories") this.page = "featured";
    else return this.close();
    this.render();
  }

  protected handle(action: InputAction) {
    const { type, direction } = action;
    if (type === "back" || type === "pause") this.leave();
    else if (type === "move") this.move(direction === "right" ? 1 : direction === "left" ? -1 : 0,
      direction === "down" ? 1 : direction === "up" ? -1 : 0);
    else if (type === "activate") this.activate();
    else if (!this.popup) this.shortcut(type);
    return true;
  }

  private shortcut(type: InputAction["type"]) {
    const item = this.detail;
    if (type === "previous" || type === "next") this.move(type === "next" ? 1 : -1, 0);
    else if (item && type === "option") this.favorite(item);
    else if (item && type === "details" && item.installed) this.menu("manage");
    else if (!item && (type === "details" || type === "confirm")) this.search();
    else if (type === "option" && this.page === "list") this.menu("filters");
    else if (type === "option") this.actions.local();
  }

  private activate() {
    const item = this.detail;
    if (this.popup) this.choices()[this.choice]?.run();
    else if (item) this.download(item);
    else if (this.page === "list") this.open(this.data.results[this.cursor]);
    else if (this.page === "categories") this.list(this.section);
    else this.open(this.data.featured[this.index]);
  }

  private download(item: Listing) {
    if (this.actions.downloads.pending.has(item.id)) return;
    if (!item.installed || item.updateAvailable) this.actions.downloads.install(item);
    else void this.change(() => this.actions.apply(item));
  }

  private favorite(item: Listing) {
    const likes = this.data.favorites;
    if (!likes.delete(item.id)) likes.add(item.id);
    void localStorage.setItem("silk.favorites", JSON.stringify([...likes]));
    this.render();
  }

  private async change(operation: () => Promise<void>) {
    if (this.busy) return;
    this.busy = true;
    this.popup = undefined;
    this.status = "";
    try {
      await operation();
      if (this.node.isConnected) {
        await this.actions.updated();
        await this.load(false);
      }
    } catch (error) {
      this.status = String(error).split("\n")[0].replace(/^(Error: )+/, "");
    } finally {
      this.busy = false;
      if (this.node.isConnected) this.render();
    }
  }

  private menu(type: Store["popup"]) {
    this.popup = type;
    this.choice = 0;
    this.render();
  }

  private choices() {
    const item = this.detail;
    const rows: { label: string; checked?: boolean; run(): void }[] = [];
    if (this.popup === "filters") {
      const { filters, assets } = this.data;
      for (const [key, label] of features) {
        if (assets && ["wallpapers", "colour_scheme"].includes(key)) continue;
        rows.push({ label, checked: filters.has(key), run: () => {
          const add = !filters.delete(key);
          if (assets) filters.clear();
          if (add) filters.add(key);
          this.cursor = 0;
          this.render();
        } });
      }
      rows.push({ label: "Refresh", run: () => { this.menu(undefined); void this.load(true); } });
    } else if (item && this.popup === "remove") {
      rows.push({ label: "Cancel", run: () => this.leave() }, { label: "Remove", run: () =>
        this.change(async () => { await this.packages.remove(item.id); this.details.pop(); }) });
    } else if (item) {
      const active = Object.values(this.actions.packs).includes(item.id);
      rows.push({ label: active ? "Use theme defaults" : "Apply", run: () => this.change(() => this.actions.apply(item)) });
      if (item.managed) rows.push({ label: "Auto-update", checked: item.autoUpdate,
        run: () => this.change(() => this.packages.setAutoUpdate(item.id, !item.autoUpdate)) });
      if (item.id !== this.actions.current && !active) {
        rows.push({ label: "Remove", run: () => this.menu("remove") });
      }
    }
    return rows;
  }

  private snapshot() {
    const item = this.detail;
    const data = this.data;
    const page = item ? "detail" : this.page;
    const results = page === "list" ? data.results : [];
    const visible = Math.max(1, Math.floor((this.screen.height / parseFloat(this.node.style.fontSize) - 56) / 119));
    if (page === "list") this.cursor = Math.max(0, Math.min(results.length - 1, this.cursor));
    const first = Math.max(0, this.cursor - visible + 1);
    const choices = this.popup ? this.choices() : [];
    this.choice = Math.max(0, Math.min(choices.length - 1, this.choice));
    this.index = Math.max(0, Math.min(data.featured.length - 1, this.index));
    return { page, item, photo: this.photo, linked: item ? data.linked(item) : [], favorite: !!item && data.favorites.has(item.id),
      featured: data.featured, index: this.index, section: this.section, choice: this.choice, choices,
      first, cursor: this.cursor, rows: results.slice(first, first + visible + 1), more: first + visible < results.length,
      category: data.category, query: data.query, assets: data.assets, filtering: !!data.filters.size, liked: data.liked,
      status: this.status || data.error, loading: data.refreshing || !data.error, refreshing: data.refreshing };
  }

  private render() {
    clearTimeout(this.timer);
    const state = this.snapshot();
    this.node.setAttribute("data-page", state.page);
    this.publish(state);
    if (state.item) requestAnimationFrame(() => {
      if (this.node.isConnected) requestAnimationFrame(() => { if (this.node.isConnected) this.scrollDetail(0); });
    });
    if (state.page === "featured" && state.featured.length > 1 && this.context.theme.settings.animation_speed !== "NONE") {
      this.timer = setTimeout(() => {
        this.index = (this.index + 1) % state.featured.length;
        this.render();
      }, 8000);
    }
  }

  private View = () => {
    const [state, setState] = createSignal(this.snapshot());
    this.publish = setState;
    const [pending] = this.progress, [arrow] = this.arrow;
    const move = (dy: number) => this.move(0, dy);
    const back = () => this.leave();
    const retry = () => { this.status = this.data.error = ""; void this.load(true); this.render(); };
    const likes = () => { this.data.liked = !this.data.liked; this.cursor = 0; this.render(); };
    return <>
      <div class="shop-waves" />
      <Switch>
        <Match when={state().item}>{item => <>
          <StoreHeader title={item().name} back={back}>
            {item().installed && !pending().has(item().id) && <ShopButton hint="X" icon="menu" action={() => this.menu("manage")} />}
            <ShopButton hint="Y" icon="thumbs_up" active={state().favorite} action={() => this.favorite(item())} />
            <Show when={pending().get(item().id)} fallback={
              <ShopButton hint="A" icon={item().updateAvailable ? "refresh" : item().installed ? "check" : "download"} active action={() => this.download(item())} />
            }>{status => <Meter class="shop-pending" id={item().id} status={status()} />}</Show>
          </StoreHeader>
          <Description item={item()} linked={state().linked} photo={state().photo} open={pack => this.open(pack)} move={dx => this.move(dx, 0)} />
          {arrow() && <More up={arrow() === "up"} move={move} />}
        </>}</Match>
        <Match when={state().page === "list"}>
          <StoreHeader title={state().query} back={back}>
            <div class="shop-switch" onClick={() => this.switchType()}>
              <Hint name="L1" /><div class="primary">{state().assets ? "Assets" : "Themes"}</div><Hint name="R1" />
            </div>
            <ShopButton icon={state().assets ? "shapes" : "filter"} active={state().filtering} action={() => this.menu("filters")} />
            {(state().category === 2 || state().liked) && <ShopButton icon="heart" active={state().liked} action={likes} />}
            <ShopButton icon="search" hint="X" action={() => this.search()} />
          </StoreHeader>
          <Show when={state().rows.length} fallback={<div class="shop-empty">{state().refreshing ? "Refreshing…" : "No matching results"}</div>}>
            <div class="shop-list">
              <For each={state().rows}>{(item, i) =>
                <Result item={item} active={state().first + i() === state().cursor} status={pending().get(item.id)}
                  open={() => { this.cursor = state().first + i(); this.open(item); }} />
              }</For>
            </div>
            {(state().more || state().first > 0) && <More up={!state().more} move={move} />}
          </Show>
        </Match>
        <Match when={state().page === "categories"}>
          <Categories cursor={state().section} choose={index => this.list(index)} />
        </Match>
        <Match when={state().page === "featured"}>
          <div class="awning" /><StoreHeader title="Silk" back={back} />
          <Show when={state().featured.length} fallback={<div class="shop-empty" onClick={retry}>{state().loading ? "Loading themes…" : "Tap to retry"}</div>}>
            <Featured items={state().featured} index={state().index} width={Math.min(this.screen.width * 0.7, this.screen.height * 1.245)}
              animate={this.context.theme.settings.animation_speed !== "NONE"} local={this.actions.local}
              choose={dx => dx ? this.move(dx, 0) : this.open(this.data.featured[this.index])} />
          </Show>
          <More move={move} />
        </Match>
      </Switch>
      <Show when={state().choices.length}>
        <div class="shop-mask" onClick={back} />
        <div class="shop-options">
          <For each={state().choices} keyed={false}>{(choice, i) =>
            <div class="shop-option" data-current={state().choice === i ? "" : undefined} onClick={() => choice().run()}>
              <div class="primary">{choice().label}</div>
              {choice().checked !== undefined && <Glyph name={choice().checked ? "check" : "add"} />}
            </div>
          }</For>
        </div>
      </Show>
      {state().status && <div class="shop-status" onClick={retry}>{state().status}</div>}
    </>;
  };

  private scrollDetail(delta: number) {
    const content = this.node.querySelector<HTMLElement>(".shop-content");
    if (!content) return;
    const viewport = content.parentElement!.getBoundingClientRect().height;
    if (!viewport) return;
    const extent = Math.max(0, content.getBoundingClientRect().height - viewport + 36 * parseFloat(this.node.style.fontSize));
    this.info = Math.max(0, Math.min(extent, this.info + delta * viewport * 0.72));
    content.style.transform = "translateY(-" + this.info + "px)";
    this.arrow[1](extent <= 0 ? undefined : this.info >= extent ? "up" : "down");
  }
}
