import { createEffect, createMemo, createSignal, onSettled } from "solid-js";
import type { CoverLayout } from "./cover-layout";

export function useWallZoom(root: () => HTMLElement, arrange: (zoom: number) => ReturnType<typeof CoverLayout.arrange>) {
  const [zoom, setZoom] = createSignal(1);
  const layout = createMemo(() => arrange(zoom()));
  const contacts = new Map<number, PointerEvent>();
  let pinch: { distance: number; zoom: number; index: number; fraction: number; offset: number } | undefined;
  const clamp = (value: number) => Math.min(1.8, Math.max(0.65, value));
  const zoomWall = (event: WheelEvent) => {
    if (!event.ctrlKey || !event.deltaY) return;
    event.preventDefault();
    event.stopPropagation();
    setZoom(value => clamp(Math.round((value - Math.sign(event.deltaY) * 0.1) * 10) / 10));
  };

  const start = () => {
    pinch = undefined;
    if (contacts.size !== 2) return;
    const [a, b] = contacts.values();
    const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
    if (!distance) return;
    const wall = root();
    const bounds = wall.firstElementChild!.getBoundingClientRect();
    const x = (a.clientX + b.clientX) / 2 - bounds.left;
    const y = (a.clientY + b.clientY) / 2 - bounds.top;
    const covers = layout().placements;
    const index = covers.findIndex(tile => tile.y + tile.height > y && tile.x + tile.width > x);
    const tile = covers[index];
    pinch = { distance, zoom: zoom(), index, fraction: tile ? (y - tile.y) / tile.height : 0, offset: y - wall.scrollTop };
  };
  const down = (event: PointerEvent) => {
    if (event.pointerType !== "touch") return;
    contacts.set(event.pointerId, event);
    if (contacts.size < 2) return;
    for (const id of contacts.keys()) root().setPointerCapture(id);
    event.preventDefault();
    start();
  };
  const move = (event: PointerEvent) => {
    if (!contacts.has(event.pointerId)) return;
    contacts.set(event.pointerId, event);
    if (contacts.size !== 2) return;
    event.preventDefault();
    if (!pinch) return start();
    const [a, b] = contacts.values();
    const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
    setZoom(clamp(Math.round(pinch.zoom * distance / pinch.distance * 100) / 100));
  };
  const release = (event: PointerEvent) => {
    if (event.type === "lostpointercapture" && event.target !== root()) return;
    if (!contacts.delete(event.pointerId)) return;
    if (root().hasPointerCapture(event.pointerId)) event.preventDefault();
    start();
  };

  createEffect(layout, ({ placements }) => {
    if (!pinch) return;
    const tile = placements[pinch.index];
    if (tile) root().scrollTop = tile.y + tile.height * pinch.fraction - pinch.offset;
  });
  onSettled(() => {
    const wall = root();
    wall.addEventListener("pointerdown", down);
    wall.addEventListener("pointermove", move);
    wall.addEventListener("lostpointercapture", release);
    window.addEventListener("pointerup", release, true);
    window.addEventListener("pointercancel", release, true);
    return () => {
      wall.removeEventListener("pointerdown", down);
      wall.removeEventListener("pointermove", move);
      wall.removeEventListener("lostpointercapture", release);
      window.removeEventListener("pointerup", release, true);
      window.removeEventListener("pointercancel", release, true);
    };
  });
  return { layout, zoomWall };
}
