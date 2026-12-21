export interface Observer {
  depend(cell: Cell): void;
  invalidate(): void;
}

export class Cell<T = unknown> {
  static active: Observer | null = null;
  private observers = new Set<Observer>();

  constructor(protected current: T) {}

  static untracked<R>(run: () => R): R {
    const previous = Cell.active;
    Cell.active = null;
    try {
      return run();
    } finally {
      Cell.active = previous;
    }
  }

  read(): T {
    Cell.active?.depend(this as Cell);
    return this.current;
  }

  peek(): T {
    return this.current;
  }

  write(value: T) {
    if (Object.is(value, this.current)) return false;
    this.current = value;
    this.notify();
    return true;
  }

  notify() {
    for (const observer of [...this.observers]) observer.invalidate();
  }

  subscribe(observer: Observer) {
    this.observers.add(observer);
  }

  unsubscribe(observer: Observer) {
    this.observers.delete(observer);
  }
}

export class Effect implements Observer {
  private dependencies = new Set<Cell>();
  private running = false;
  private disposed = false;

  private dirty = false;
  private queued = false;

  constructor(private run: () => void, private label = "", private settles = false, private deferred = false) {}

  depend(cell: Cell) {
    if (this.dependencies.has(cell)) return;
    this.dependencies.add(cell);
    cell.subscribe(this);
  }

  invalidate() {
    if (this.running && this.settles) {
      this.dirty = true;
      return;
    }
    if (this.running) {
      console.warn(`sleipnir: binding loop ${this.label}`);
      return;
    }
    if (!this.deferred) return this.evaluate();
    if (this.queued) return;
    this.queued = true;
    queueMicrotask(() => {
      this.queued = false;
      this.evaluate();
    });
  }

  evaluate() {
    if (this.disposed) return;
    for (let pass = 0; pass < 4; pass++) {
      this.dirty = false;
      this.pass();
      if (!this.dirty) return;
    }
    console.warn(`sleipnir: binding loop ${this.label}`);
  }

  private pass() {
    this.release();
    const previous = Cell.active;
    Cell.active = this;
    this.running = true;
    try {
      this.run();
    } finally {
      this.running = false;
      Cell.active = previous;
    }
  }

  private release() {
    for (const cell of this.dependencies) cell.unsubscribe(this);
    this.dependencies.clear();
  }

  dispose() {
    this.disposed = true;
    this.release();
  }
}
