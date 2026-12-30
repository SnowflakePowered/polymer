export class Marquee {
  private readonly inner = document.createElement("span");
  private readonly label = document.createElement("span");
  private readonly copy = document.createElement("span");
  private readonly reference = document.createElement("span");
  private observer: ResizeObserver | null = null;
  private host: HTMLElement | null = null;
  private key = "";
  private text = "";
  private frame = 0;
  private cycle = 0;

  get scrolling() {
    return this.cycle > 0;
  }

  show(host: HTMLElement, text: string, speed: number, delay: number, gap: number, interval = 0) {
    const key = JSON.stringify([text, speed, delay, gap, interval]);
    if (host === this.host && key === this.key) {
      if (this.inner.parentNode !== host) {
        host.textContent = "";
        host.appendChild(this.inner);
      }
      return;
    }
    this.stop();
    this.host = host;
    this.key = key;
    this.text = text;
    const column = host.style.flexDirection === "column";
    this.inner.style.cssText = `display:inline-block;flex:none;white-space:pre${column ? ";align-self:flex-start" : ""}`;
    this.label.style.display = "inline-block";
    this.label.textContent = text;
    this.reference.style.cssText = "position:absolute;visibility:hidden;white-space:pre";
    this.reference.textContent = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    this.inner.replaceChildren(this.label, this.reference);
    host.textContent = "";
    host.appendChild(this.inner);
    let started = 0, rate = 0;
    const alignment = host.style.justifyContent;
    const tick = (now: number) => {
      if (this.inner.parentNode !== host) return this.stop();
      const local = (now - started) % this.cycle;
      this.inner.style.transform = `translateX(${local < delay ? 0 : -(local - delay) * rate / 1000}px)`;
      this.frame = requestAnimationFrame(tick);
    };
    const measure = () => {
      if (this.inner.parentNode !== host) return this.stop();
      const width = this.label.offsetWidth, size = this.reference.offsetWidth;
      const scroll = width > host.clientWidth && size > 0 && speed > 0;
      cancelAnimationFrame(this.frame);
      this.cycle = 0;
      this.inner.style.transform = "";
      if (column) {
        this.inner.style.alignSelf = scroll ? "flex-start" : "";
        host.style.overflow = scroll ? "hidden" : "visible";
      }
      else host.style.justifyContent = scroll ? "flex-start" : alignment;
      if (!scroll) return this.copy.remove();
      rate = interval ? 1000 / interval : size * 0.247 * speed;
      const spacing = size * 0.247 * gap;
      this.copy.style.cssText = `display:inline-block;padding-left:${spacing}px`;
      this.copy.textContent = text;
      this.inner.appendChild(this.copy);
      this.cycle = delay + (width + spacing) / rate * 1000;
      started = performance.now();
      this.frame = requestAnimationFrame(tick);
    };
    this.observer = new ResizeObserver(measure);
    for (const node of [host, this.label, this.reference]) this.observer.observe(node);
    this.frame = requestAnimationFrame(measure);
  }

  stop() {
    cancelAnimationFrame(this.frame);
    this.observer?.disconnect();
    this.observer = null;
    if (this.host && this.inner.parentNode === this.host) this.host.textContent = this.text;
    this.host = null;
    this.key = "";
    this.cycle = 0;
    this.inner.style.transform = "";
  }
}
