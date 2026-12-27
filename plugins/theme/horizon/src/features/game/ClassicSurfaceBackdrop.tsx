import { createTrackedEffect, onSettled } from "solid-js";
import type { HTMLTrackedSurfaceElement } from "@polymer-fe/frontend";
import { useShell } from "../../app/shell-context";
import "./ClassicSurfaceBackdrop.css";

export function ClassicSurfaceBackdrop(props: { surface?: () => HTMLElement | undefined; revision?: number }) {
  const shell = useShell();
  let backdrop!: HTMLDivElement;
  let frame = 0;
  const setSideInset = (sideInset: number) => {
    backdrop.style.setProperty("--surface-side-inset", `${sideInset}px`);
    const height = Math.max(1, Math.round(16 * devicePixelRatio)) / devicePixelRatio;
    backdrop.style.setProperty("--moire-pattern-width", `${height * 20}px`);
    backdrop.style.setProperty("--moire-pattern-height", `${height}px`);
  };
  const update = () => {
    const surface = props.surface?.() as HTMLTrackedSurfaceElement | undefined;
    const preferred = surface?.preferredSize;
    const bounds = backdrop.getBoundingClientRect();
    if (!preferred?.width || !preferred.height || !bounds.width || !bounds.height) {
      setSideInset(Math.min(bounds.width / 2, 288));
      return;
    }
    const fittedWidth = Math.min(bounds.width, bounds.height * preferred.width / preferred.height);
    setSideInset(Math.max(0, (bounds.width - fittedWidth) / 2));
  };
  const schedule = () => {
    if (frame) cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => { frame = 0; update(); });
  };
  createTrackedEffect(() => { props.revision; props.surface?.(); schedule(); });
  onSettled(() => {
    const observer = new ResizeObserver(schedule);
    observer.observe(backdrop);
    schedule();
    return () => { observer.disconnect(); if (frame) cancelAnimationFrame(frame); };
  });
  return <div ref={backdrop} class="horizon-classic-backdrop" data-moire={shell.model.moireBackground ? undefined : "off"} aria-hidden="true"><span class="horizon-moire-left" /><span /><span class="horizon-moire-right" /></div>;
}
