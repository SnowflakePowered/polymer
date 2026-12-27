import { QObject, type Property, type Signal } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Text } from "./text";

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
    this.property("name")!.store("");
    this.property("status")!.store(source ? 2 : 0);
    if (!source) return;
    const face = await fetch(source).then(async response => response.ok ? FontLoader.describe(new DataView(await response.arrayBuffer())) : null).catch(() => null);
    if (this.destroyed || this.property("source")!.peek() !== source) return;
    if (!face?.family) return this.property("status")!.store(3);
    const { family, weight, italic } = face;
    FontLoader.faces ??= document.head.appendChild(document.createElement("style"));
    FontLoader.faces.textContent += `@font-face { font-family: "${family}"; src: url("${source}"); font-weight: ${weight}; font-style: ${italic ? "italic" : "normal"}; }\n`;
    this.property("name")!.store(family);
    this.property("status")!.store(1);
    for (const delay of [100, 500]) setTimeout(() => Text.refresh(), delay);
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

/** QtQml `Connections`: runs its `onSignal` handlers, and `function onSignal()` declarations, when `target` emits those signals. */
export class Connections extends QObject {
  static override readonly properties: typeof QObject.properties = { target: { type: "var", value: null }, enabled: { type: "bool", value: true }, ignoreUnknownSignals: { type: "bool" } };
  private routes = new Map<string, (params: readonly string[]) => Function>();
  private links: [Signal, Function][] = [];
  private watcher = new Effect(() => this.link(), "connections");

  route(name: string, compile: (params: readonly string[]) => Function) {
    this.routes.set(name, compile);
  }

  override componentComplete() {
    super.componentComplete();
    this.watcher.evaluate();
  }

  private link() {
    const target = this.property("target")!.get(), enabled = this.property("enabled")!.get();
    Cell.untracked(() => {
      this.unlink();
      if (!enabled || !(target instanceof QObject)) return;
      const declared = Object.getOwnPropertyNames(this).filter(name => /^on[A-Z]/.test(name) && typeof (this as Record<string, unknown>)[name] === "function");
      for (const name of new Set([...this.routes.keys(), ...declared])) {
        const signal = target.signal(name[2].toLowerCase() + name.slice(3));
        if (!signal) continue;
        const handler = this.routes.get(name)?.(signal.params) ?? (this as Record<string, unknown>)[name] as Function;
        signal.connect(handler);
        this.links.push([signal, handler]);
      }
    });
  }

  private unlink() {
    for (const [signal, handler] of this.links) signal.disconnect(handler);
    this.links = [];
  }

  override destroy() {
    this.watcher.dispose();
    this.unlink();
    super.destroy();
  }
}
QObject.install(Connections);

/** QtQml `Binding`: drives `target.property` from `value` while `when` holds, then restores what was there before. */
export class Binding extends QObject {
  static override readonly properties: typeof QObject.properties = {
    target: { type: "var", value: null }, property: { type: "string" }, value: { type: "var" }, when: { type: "bool", value: true }, delayed: { type: "bool" }, restoreMode: { type: "int", value: 3 },
  };
  static override readonly enums: typeof QObject.enums = { RestoreNone: 0, RestoreBinding: 1, RestoreValue: 2, RestoreBindingOrValue: 3 };
  private saved: { destination: Property; value: unknown; source: (() => unknown) | null } | null = null;
  private readonly effect = new Effect(() => {
    const target = this.property("target")!.get(), name = this.property("property")!.get() as string, value = this.property("value")!.get();
    const destination = this.property("when")!.get() && target instanceof QObject ? target.property(name) ?? null : null;
    Cell.untracked(() => this.apply(destination, value));
  }, "binding element");

  attachTo(target: QObject, name: string) {
    this.property("target")!.set(target);
    this.property("property")!.set(name);
  }

  private apply(destination: Property | null, value: unknown) {
    if (this.saved && this.saved.destination !== destination) this.restore();
    if (!destination) return;
    this.saved ??= { destination, value: destination.peek(), source: destination.source };
    destination.set(value);
  }

  private restore() {
    const { destination, value, source } = this.saved!, mode = this.property("restoreMode")!.peek() as number;
    this.saved = null;
    if (source && mode & 1) destination.bind(source, "restored binding");
    else if (mode & 2) destination.set(value);
  }

  override componentComplete() {
    super.componentComplete();
    this.effect.evaluate();
  }

  override destroy() {
    this.effect.dispose();
    super.destroy();
  }
}
QObject.install(Binding);
