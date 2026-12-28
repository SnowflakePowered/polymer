import { For, onSettled } from "solid-js";
import { Portal } from "@solidjs/web";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { useShell } from "../app/shell";
import { useSounds } from "./sounds";

export type BalloonItem = { label: string; danger?: boolean; run(): void };
type BalloonProps = { title: string; at: readonly [number, number]; reach: number; items: readonly BalloonItem[]; onClose(): void };

const WIDTH = 304, ROW = 60, PADDING = 12, TAIL = 24, ROUND = 18, MARGIN = 8;

/** A stack of dark rows in a glass speech balloon whose tail points at the button that opened it, in Vita pixels. */
export function Balloon(props: BalloonProps) {
  return <Portal><BalloonBody {...props} /></Portal>;
}

function BalloonBody(props: BalloonProps) {
  let root!: HTMLElement;
  const home = useShell().home, sounds = useSounds();
  onSettled(() => sounds.play("dialog"));
  useInputScope(() => ({ root, overlay: true, navigation: true, initialFocus: () => root.querySelector<HTMLElement>("button"), handle: action => {
    if (action.type !== "back") return false;
    props.onClose();
    return true;
  } }));
  const height = () => Math.min(props.items.length * ROW + 2 * PADDING,
    Math.max(props.at[1], home.height() - props.at[1]) - props.reach - TAIL - MARGIN);
  const below = () => props.at[1] + props.reach + TAIL + height() <= home.height() - MARGIN;
  const left = () => Math.max(MARGIN, Math.min(window.innerWidth / home.unit() - WIDTH - MARGIN, props.at[0] - 70));
  const top = () => below() ? props.at[1] + props.reach + TAIL : props.at[1] - props.reach - TAIL - height();
  const outline = () => {
    const tip = Math.max(ROUND, Math.min(WIDTH - ROUND, props.at[0] - left())), inward = tip < WIDTH / 2 ? 1 : -1;
    const [start, end] = [tip + 8 * inward, tip + 36 * inward].sort((a, b) => a - b);
    const up = below() ? `H${start} L${tip} ${-TAIL} L${end} 0` : "", down = below() ? "" : `H${end} L${tip} ${height() + TAIL} L${start} ${height()}`;
    const corner = (x: number, y: number) => `A${ROUND} ${ROUND} 0 0 1 ${x} ${y}`;
    return `M${ROUND} 0 ${up} H${WIDTH - ROUND} ${corner(WIDTH, ROUND)} V${height() - ROUND} ${corner(WIDTH - ROUND, height())} ${down} H${ROUND} ${corner(0, height() - ROUND)} V${ROUND} ${corner(ROUND, 0)}Z`;
  };
  return <div class="ob-balloon-scrim" onClick={event => { if (event.target === event.currentTarget) props.onClose(); }}>
    <section ref={root} class="ob-balloon" role="menu" aria-label={props.title} data-below={below() ? "" : undefined} style={{ left: `${left() / 16}rem`, top: `${top() / 16}rem`, height: `${height() / 16}rem` }}>
      <svg viewBox={`-4 ${-TAIL - 4} ${WIDTH + 8} ${height() + 2 * TAIL + 8}`} style={{ height: `${(height() + 2 * TAIL + 8) / 16}rem` }} aria-hidden="true">
        <path d={outline()} transform="translate(0 4)" fill="none" stroke="#000000" stroke-opacity="0.25" stroke-width="7" />
        <path d={outline()} fill="#ffffff" fill-opacity="0.2" stroke="#000000" stroke-opacity="0.3" stroke-width="5" />
        <path d={outline()} fill="none" stroke="#ffffff" stroke-opacity="0.5" stroke-width="2" />
      </svg>
      <For each={props.items}>{item => <button type="button" role="menuitem" class="ob-balloon-row" data-danger={item.danger ? "" : undefined} onClick={() => { sounds.play("decide"); item.run(); }}>{item.label}</button>}</For>
    </section>
  </div>;
}
