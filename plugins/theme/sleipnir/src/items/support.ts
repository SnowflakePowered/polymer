import { QObject } from "../engine/object";

/** The `Component` attached object, which carries `onCompleted` and `onDestruction`. */
export class ComponentAttached extends QObject {
  static override readonly signals: typeof QObject.signals = { completed: [], destruction: [] };
  static override readonly enums: typeof QObject.enums = { Null: 0, Ready: 1, Loading: 2, Error: 3, PreferSynchronous: 0, Asynchronous: 1 };

  static attach(object: QObject, create: boolean) {
    return create ? object.attached("Component", () => new ComponentAttached()) : object.attachments.get("Component") ?? null;
  }
}
QObject.install(ComponentAttached);

export class Timer extends QObject {
  static override readonly properties: typeof QObject.properties = { interval: { type: "int", value: 1000 }, running: { type: "bool" }, repeat: { type: "bool" }, triggeredOnStart: { type: "bool" } };
  static override readonly signals: typeof QObject.signals = { triggered: [] };
  static override readonly methods: typeof QObject.methods = ["start", "stop", "restart"];
  private handle = 0;

  override changed(name: string) {
    super.changed(name);
    if (this.completed && (name === "running" || name === "interval" || name === "repeat")) this.schedule();
  }

  override componentComplete() {
    super.componentComplete();
    this.schedule();
  }

  private schedule() {
    clearTimeout(this.handle);
    clearInterval(this.handle);
    this.handle = 0;
    if (!this.property("running")!.peek() || this.destroyed) return;
    const interval = this.property("interval")!.peek() as number;
    if (this.property("triggeredOnStart")!.peek()) queueMicrotask(() => this.signal("triggered")!.emit());
    this.handle = this.property("repeat")!.peek()
      ? setInterval(() => this.signal("triggered")!.emit(), interval) as unknown as number
      : setTimeout(() => {
        this.property("running")!.store(false);
        this.signal("triggered")!.emit();
      }, interval) as unknown as number;
  }

  start() {
    this.property("running")!.set(true);
  }

  stop() {
    this.property("running")!.set(false);
  }

  restart() {
    this.stop();
    this.start();
  }

  override destroy() {
    super.destroy();
    clearTimeout(this.handle);
    clearInterval(this.handle);
  }
}
QObject.install(Timer);

/** `FontLoader`: registers a theme font under the family and weight stored in the font file itself. */
export class FontLoader extends QObject {
  static override readonly properties: typeof QObject.properties = { source: { type: "url" }, name: { type: "string" }, status: { type: "int" } };
  static override readonly enums: typeof QObject.enums = { Null: 0, Ready: 1, Loading: 2, Error: 3 };
  private static faces: HTMLStyleElement | null = null;

  override changed(name: string) {
    super.changed(name);
    if (name === "source") void this.load(String(this.property("source")!.peek()));
  }

  private async load(source: string) {
    this.property("status")!.store(source ? 2 : 0);
    if (!source) return;
    const fallback = decodeURIComponent(source.split("/").pop() ?? "").replace(/\.[^.]+$/, "");
    const face = await fetch(source).then(response => response.arrayBuffer()).then(bytes => FontLoader.describe(new DataView(bytes))).catch(() => null);
    const family = face?.family || fallback;
    FontLoader.faces ??= document.head.appendChild(document.createElement("style"));
    FontLoader.faces.textContent += `@font-face { font-family: "${family}"; src: url("${source}"); font-weight: ${face?.weight ?? 400}; font-style: ${face?.italic ? "italic" : "normal"}; }\n`;
    this.property("name")!.store(family);
    this.property("status")!.store(1);
  }

  private static table(view: DataView, tag: string) {
    const tables = view.getUint16(4);
    for (let index = 0; index < tables; index++) {
      const record = 12 + index * 16;
      const name = String.fromCharCode(...[0, 1, 2, 3].map(offset => view.getUint8(record + offset)));
      if (name === tag) return view.getUint32(record + 8);
    }
    return -1;
  }

  private static text(view: DataView, table: number, id: number) {
    const count = view.getUint16(table + 2), strings = table + view.getUint16(table + 4);
    for (let index = 0; index < count; index++) {
      const record = table + 6 + index * 12;
      if (view.getUint16(record + 6) !== id) continue;
      const platform = view.getUint16(record), length = view.getUint16(record + 8), offset = strings + view.getUint16(record + 10);
      const wide = platform === 0 || platform === 3;
      const codes = Array.from({ length: wide ? length / 2 : length }, (_, at) => wide ? view.getUint16(offset + at * 2) : view.getUint8(offset + at));
      return String.fromCharCode(...codes);
    }
    return "";
  }

  static describe(view: DataView) {
    const names = FontLoader.table(view, "name"), metrics = FontLoader.table(view, "OS/2");
    if (names < 0) return null;
    const family = FontLoader.text(view, names, 16) || FontLoader.text(view, names, 1);
    return { family, weight: metrics >= 0 ? view.getUint16(metrics + 4) : 400, italic: metrics >= 0 && (view.getUint16(metrics + 62) & 1) === 1 };
  }
}
QObject.install(FontLoader);
