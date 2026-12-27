export class Swipe {
  private start?: PointerEvent;

  constructor(root: HTMLElement, move: (dx: number, dy: number) => void) {
    root.addEventListener("pointerdown", event => {
      if (!(event.target as Element).closest(".slider-controls")) this.start = event;
    });
    root.addEventListener("pointermove", event => {
      if (event.pointerId !== this.start?.pointerId) return;
      if (Math.hypot(event.clientX - this.start.clientX, event.clientY - this.start.clientY) > 14) {
        root.setPointerCapture(event.pointerId);
        event.preventDefault();
      }
    });
    root.addEventListener("pointerup", event => {
      if (event.pointerId !== this.start?.pointerId) return;
      const { clientX, clientY } = this.start;
      this.start = undefined;
      if (!root.hasPointerCapture(event.pointerId)) return;
      event.preventDefault();
      move(event.clientX - clientX, event.clientY - clientY);
    });
    root.addEventListener("pointercancel", () => this.start = undefined);
  }
}
