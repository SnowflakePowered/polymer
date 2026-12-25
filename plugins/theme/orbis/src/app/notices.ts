import { createSignal } from "solid-js";
import type { Notification } from "@polymer-fe/frontend/notifications";

const LIMIT = 30;
export type Notice = Notification & { unseen: boolean };

/** Every notification raised since the theme started, newest first, and whether it has been looked at. */
export class NoticeLog {
  private readonly signal = createSignal<readonly Notice[]>([]);
  private live = new Set<string>();
  readonly items = this.signal[0];
  readonly unseen = () => this.items().filter(item => item.unseen).length;

  private static changed(before: Notification, after: Notification) {
    return before.state !== after.state || after.state !== "running" && (before.title !== after.title || before.message !== after.message);
  }

  follow(current: Record<string, Notification>) {
    const known = new Map(this.signal[0]().map(item => [item.id, item]));
    const raised: Notice[] = [];
    for (const item of Object.values(current)) {
      const before = known.get(item.id);
      const kept = before && this.live.has(item.id) && !NoticeLog.changed(before, item);
      if (kept) known.set(item.id, { ...item, unseen: before.unseen });
      else { known.delete(item.id); raised.unshift({ ...item, unseen: true }); }
    }
    this.live = new Set(Object.keys(current));
    this.signal[1]([...raised, ...[...known.values()].filter(item => item.state !== "running" || this.live.has(item.id))].slice(0, LIMIT));
  }

  see() {
    this.signal[1](items => items.map(item => ({ ...item, unseen: false })));
  }
}
