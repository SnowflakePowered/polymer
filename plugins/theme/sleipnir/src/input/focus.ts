import type { Item } from "../items/item";

/** Tracks the focused item of each focus scope and which chain of items has active focus. */
export class FocusManager {
  private static windowFocus: Item | null = null;
  private static active = new Set<Item>();
  private static updating = false;

  private static scopeOf(item: Item) {
    for (let parent = item.parent; parent; parent = parent.parent) if (parent.isFocusScope) return parent;
    return null;
  }

  private static focused(scope: Item | null) {
    return scope ? scope.scopedFocusItem : FocusManager.windowFocus;
  }

  private static setFocused(scope: Item | null, item: Item | null) {
    if (scope) scope.scopedFocusItem = item;
    else FocusManager.windowFocus = item;
  }

  static focusChanged(item: Item) {
    if (FocusManager.updating || !item.parent) return;
    const scope = FocusManager.scopeOf(item), previous = FocusManager.focused(scope);
    if (item.property("focus")!.peek()) {
      if (previous && previous !== item) {
        FocusManager.updating = true;
        previous.property("focus")!.store(false);
        FocusManager.updating = false;
      }
      FocusManager.setFocused(scope, item);
    } else if (previous === item) FocusManager.setFocused(scope, null);
    FocusManager.refresh();
  }

  private static chain() {
    const chain: Item[] = [];
    for (let current = FocusManager.windowFocus; current && !current.destroyed; current = current.isFocusScope ? current.scopedFocusItem : null) chain.push(current);
    return chain;
  }

  private static refresh() {
    const chain = new Set(FocusManager.chain());
    for (const item of FocusManager.active) if (!chain.has(item)) item.property("activeFocus")!.store(false);
    for (const item of chain) item.property("activeFocus")!.store(true);
    FocusManager.active = chain;
  }

  static target() {
    return FocusManager.chain().pop() ?? null;
  }

  static reset() {
    FocusManager.windowFocus = null;
    FocusManager.active.clear();
  }
}
