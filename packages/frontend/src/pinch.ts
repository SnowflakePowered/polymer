export interface PinchHandler {
  start?(clientX: number, clientY: number): void;
  change(scale: number): void;
  end?(): void;
}

export function bindPinch(root: HTMLElement, handler: PinchHandler) {
  const view = root.ownerDocument.defaultView ?? window;
  const contacts = new Map<number, PointerEvent>();
  let baseline = 0;

  const update = () => {
    if (contacts.size !== 2) {
      if (baseline) handler.end?.();
      baseline = 0;
      return;
    }
    const [a, b] = contacts.values();
    const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
    if (!distance) return;
    if (baseline) handler.change(distance / baseline);
    else {
      baseline = distance;
      handler.start?.((a.clientX + b.clientX) / 2, (a.clientY + b.clientY) / 2);
    }
  };
  const down = (event: PointerEvent) => {
    if (event.pointerType !== "touch") return;
    contacts.set(event.pointerId, event);
    if (contacts.size < 2) return;
    for (const id of contacts.keys()) root.setPointerCapture(id);
    event.preventDefault();
    update();
  };
  const move = (event: PointerEvent) => {
    if (!contacts.has(event.pointerId)) return;
    contacts.set(event.pointerId, event);
    if (contacts.size !== 2) return;
    event.preventDefault();
    update();
  };
  const release = (event: PointerEvent) => {
    if (event.type === "lostpointercapture" && event.target !== root) return;
    if (!contacts.delete(event.pointerId)) return;
    if (root.hasPointerCapture(event.pointerId)) event.preventDefault();
    update();
  };
  const reset = () => {
    for (const id of contacts.keys()) {
      if (root.hasPointerCapture(id)) root.releasePointerCapture(id);
    }
    contacts.clear();
    update();
  };

  root.addEventListener("pointerdown", down);
  root.addEventListener("pointermove", move);
  root.addEventListener("lostpointercapture", release);
  view.addEventListener("pointerup", release, true);
  view.addEventListener("pointercancel", release, true);
  view.addEventListener("blur", reset);
  return () => {
    root.removeEventListener("pointerdown", down);
    root.removeEventListener("pointermove", move);
    root.removeEventListener("lostpointercapture", release);
    view.removeEventListener("pointerup", release, true);
    view.removeEventListener("pointercancel", release, true);
    view.removeEventListener("blur", reset);
    reset();
  };
}
