export class Pinch {
  private contacts = new Map<number, PointerEvent>();
  private baseline = 0;

  constructor(root: HTMLElement, private zoom: (delta: number) => void) {
    root.addEventListener("pointerdown", event => {
      if (event.pointerType !== "touch") return;
      this.contacts.set(event.pointerId, event);
      if (this.contacts.size < 2) return;
      for (const id of this.contacts.keys()) root.setPointerCapture(id);
      this.baseline = this.distance();
      event.preventDefault();
    });
    root.addEventListener("pointermove", event => {
      if (!this.contacts.has(event.pointerId)) return;
      this.contacts.set(event.pointerId, event);
      if (this.contacts.size !== 2) return;
      event.preventDefault();
      const distance = this.distance();
      if (!distance) return;
      const ratio = distance / (this.baseline || distance);
      if (ratio < 0.7 || ratio > 1.3) {
        this.zoom(ratio < 0.7 ? 1 : -1);
        this.baseline = distance;
      } else if (!this.baseline) this.baseline = distance;
    });
    const release = (event: PointerEvent) => {
      if (!this.contacts.delete(event.pointerId)) return;
      if (root.hasPointerCapture(event.pointerId)) event.preventDefault();
      this.baseline = this.contacts.size === 2 ? this.distance() : 0;
    };
    root.addEventListener("pointerup", release);
    root.addEventListener("pointercancel", release);
    root.addEventListener("lostpointercapture", release);
  }

  private distance() {
    const [a, b] = this.contacts.values();
    return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
  }
}
