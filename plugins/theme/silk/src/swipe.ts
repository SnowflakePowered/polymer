export class Swipe {
  private start?: PointerEvent;

  constructor(root: HTMLElement, move: (dx: number, dy: number) => void, stride = 0) {
    let stepped = false;
    root.addEventListener("pointerdown", event => {
      stepped = false;
      if (!(event.target as Element).closest(".slider-controls, [role=slider]")) this.start = event;
    });
    root.addEventListener("pointermove", event => {
      if (event.pointerId !== this.start?.pointerId) return;
      if (Math.hypot(event.clientX - this.start.clientX, event.clientY - this.start.clientY) > 14) {
        root.setPointerCapture(event.pointerId);
        const dy = event.clientY - this.start.clientY;
        if (stride && Math.abs(dy) >= stride) {
          move(0, dy);
          this.start = event;
          stepped = true;
        }
        event.preventDefault();
      }
    });
    root.addEventListener("pointerup", event => {
      if (event.pointerId !== this.start?.pointerId) return;
      const { clientX, clientY } = this.start;
      this.start = undefined;
      if (!root.hasPointerCapture(event.pointerId)) return;
      event.preventDefault();
      if (!stepped) move(event.clientX - clientX, event.clientY - clientY);
    });
    root.addEventListener("pointercancel", () => this.start = undefined);
  }
}
