import { Meter, type Progress } from "./activity";
import { features, type Listing } from "./catalog";
import { createSignal, For, Show, type ParentProps } from "solid-js";
import { Motion } from "solid-motion";
import { BackButton, Glyph, Hint } from "./glyph";

export const sections = [
  ["Popular", "Most downloaded themes", "crown"],
  ["New", "Recently added themes", "effect"],
  ["Browse", "Browse all asset packs", "cursor_place"],
  ["Installed", "Manage your downloads", "check"],
  ["Check for updates", "See if installed themes have updates", "download"],
  ["My themes", "Apply or import a local theme", "folder"],
];

export function StoreHeader(props: ParentProps<{ title: string; back(): void }>) {
  return <div class="store-head">
    <BackButton back={props.back} /><div class="page-title">{props.title}</div>{props.children}
  </div>;
}

export function ShopButton(props: { hint?: string; icon: string; action(): void; active?: boolean }) {
  return <div class="shop-button" data-active={props.active ? "" : undefined} onClick={() => props.action()}>
    {props.hint && <Hint name={props.hint} />}<Glyph name={props.icon} />
  </div>;
}

export function More(props: { up?: boolean; move(delta: number): void }) {
  return <div class="shop-more" data-up={props.up ? "" : undefined} onClick={() => props.move(props.up ? -1 : 1)}>
    <Glyph name={props.up ? "overflow_up" : "overflow_down"} tint="orange" />
  </div>;
}

function Preview(props: { item: Listing; index?: number }) {
  const [failed, setFailed] = createSignal<string>();
  const image = () => props.item.images?.[props.index ?? 0];
  return <div class="shop-preview">
    <Glyph name={props.item.metadata?.category ? "shapes" : "palette"} tint="orange" />
    <Show when={image() && image() !== failed()}><img src={image()} onError={() => setFailed(image())} /></Show>
  </div>;
}

export function Featured(props: { items: Listing[]; index: number; width: number; animate: boolean; choose(delta: number): void; local(): void }) {
  const current = () => props.items[props.index];
  const cards = () => props.items.slice(Math.max(0, props.index - 1), props.index + 2);
  return <div class="shop-stage" style={{ width: props.width + "px", height: props.width * 33 / 56 + "px" }}>
    <For each={cards()}>{item => {
      const offset = () => props.items.indexOf(item) - props.index;
      return <Motion.div class="shop-frame" initial={false} onClick={() => props.choose(offset())}
        style={{ "z-index": offset() ? 0 : 1 }}
        animate={{ x: offset() * 89 + "%", scale: offset() ? 0.65 : 1, opacity: offset() ? 0.7 : 1 }}
        transition={{ duration: props.animate ? 0.32 : 0, ease: [0.33, 1, 0.68, 1] }}>
        <Preview item={item} />
        <div class="shop-badge"><Glyph name={item.metadata?.category ? "shapes" : "palette"} /></div>
      </Motion.div>;
    }}</For>
    <div class="shop-tag" onClick={props.local}>
      <Hint name="Y" /><div class="shop-label"><div class="page-title">{current()?.name}</div>
        <div class="secondary">{current()?.authors.join(", ")}</div></div><Glyph name="palette" />
    </div>
  </div>;
}

export function Categories(props: { cursor: number; choose(index: number): void }) {
  const first = () => props.cursor < 3 ? 0 : 3;
  return <>
    <div class="shop-categories">
      <For each={sections.slice(first(), first() + 3)}>{([title, subtitle, icon], i) =>
        <div class="shop-section" data-current={i() + first() === props.cursor ? "" : undefined}
          onClick={() => props.choose(i() + first())}>
          <Glyph name={icon} tint="orange" /><div class="primary">{title}</div><div class="secondary">{subtitle}</div>
        </div>
      }</For>
    </div>
    <div class="shop-divider" onClick={() => props.choose(first() ? -1 : -2)} />
  </>;
}

function Badges(props: { item: Listing }) {
  return <div class="shop-features">
    <For each={[...features].reverse()}>{([name, , icon]) =>
      <Show when={props.item.metadata?.features?.includes(name)}><Glyph name={icon} tint="orange" /></Show>
    }</For>
  </div>;
}

export function Result(props: { item: Listing; active: boolean; status?: Progress; open(): void }) {
  return <div class="shop-result" data-current={props.active ? "" : undefined} onClick={props.open}>
    <Preview item={props.item} />
    <div class="shop-label">
      <div class="primary">{props.item.name}</div><div class="secondary">{props.item.authors.join(", ")}</div>
      <div class="shop-counts">
        <Glyph name="download" /><div class="secondary">{props.item.metadata?.downloads ?? 0}</div>
        <Glyph name="thumbs_up" /><div class="secondary">{props.item.metadata?.likes ?? 0}</div>
        {props.item.installed && !props.status && <div class="secondary">{props.item.updateAvailable ? "Update" : "Installed"}</div>}
      </div>
      <Show when={props.status} fallback={<Badges item={props.item} />}>
        {status => <Meter class="shop-pending" id={props.item.id} status={status()} />}
      </Show>
    </div>
  </div>;
}

export function Description(props: { item: Listing; photo: number; linked: Listing[]; open(pack: Listing): void; move(delta: number): void }) {
  const summary = () => [props.item.authors.join(", "), props.item.metadata?.added, props.item.latest?.split(" · ")[0]].filter(Boolean).join("  •  ");
  return <div class="shop-window">
    <div class="shop-content">
      <div class="shop-poster"><Preview item={props.item} index={props.photo} /></div>
      <div class="shop-strip">
        <ShopButton icon="overflow_left" action={() => props.move(-1)} />
        <Preview item={props.item} index={props.photo} />
        <ShopButton icon="overflow_right" action={() => props.move(1)} />
      </div>
      <div class="shop-description">
        <div class="secondary">{summary()}</div><Badges item={props.item} />
        <div class="shop-body">{props.item.description}</div>
        {!!props.linked.length && <div class="secondary">Linked assets</div>}
        <For each={props.linked}>{pack =>
          <div class="shop-linked" onClick={() => props.open(pack)}>
            <Preview item={pack} /><div class="secondary">{pack.name}</div><Glyph name="arrow_right" />
          </div>
        }</For>
      </div>
    </div>
  </div>;
}
