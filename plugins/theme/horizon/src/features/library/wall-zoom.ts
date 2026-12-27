import { createEffect, createMemo, createSignal, onSettled } from "solid-js";
import { bindPinch } from "@polymer-fe/frontend/pinch";
import type { CoverLayout } from "./cover-layout";

export function useWallZoom(root: () => HTMLElement, arrange: (zoom: number) => ReturnType<typeof CoverLayout.arrange>) {
  const [zoom, setZoom] = createSignal(1);
  const layout = createMemo(() => arrange(zoom()));
  let pinch: { zoom: number; index: number; fraction: number; offset: number } | undefined;
  const clamp = (value: number) => Math.min(1.8, Math.max(0.65, value));
  const zoomWall = (event: WheelEvent) => {
    if (!event.ctrlKey || !event.deltaY) return;
    event.preventDefault();
    event.stopPropagation();
    setZoom(value => clamp(Math.round((value - Math.sign(event.deltaY) * 0.1) * 10) / 10));
  };

  createEffect(layout, ({ placements }) => {
    if (!pinch) return;
    const tile = placements[pinch.index];
    if (tile) root().scrollTop = tile.y + tile.height * pinch.fraction - pinch.offset;
  });
  onSettled(() => bindPinch(root(), {
    start(clientX, clientY) {
      const wall = root();
      const bounds = wall.firstElementChild!.getBoundingClientRect();
      const x = clientX - bounds.left, y = clientY - bounds.top;
      const covers = layout().placements;
      const index = covers.findIndex(tile => tile.y + tile.height > y && tile.x + tile.width > x);
      const tile = covers[index];
      pinch = { zoom: zoom(), index, fraction: tile ? (y - tile.y) / tile.height : 0, offset: y - wall.scrollTop };
    },
    change(scale) {
      if (pinch) setZoom(clamp(Math.round(pinch.zoom * scale * 100) / 100));
    },
    end() { pinch = undefined; },
  }));
  return { layout, zoomWall };
}
