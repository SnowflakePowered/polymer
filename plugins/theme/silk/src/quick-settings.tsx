import { createSignal, For, onCleanup, Show } from "solid-js";
import { useDeviceStatus } from "@polymer-fe/solid/device-status";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { ShellScreen } from "@polymer-fe/theme-shell/menu";
import { Glyph } from "./glyph";

const shortcuts = [
  ["wifi", "Wi-Fi", "panel.action.WIFI"],
  ["bluetooth", "Bluetooth", "BLUETOOTH_SETTINGS"],
  ["do_not_disturb", "Do not disturb", "ZEN_MODE_SETTINGS"],
  ["handheld", "Controller mapping", ""],
  ["settings", "Android settings", "SETTINGS"],
] as const;

export class QuickSettings {
  private focus = createSignal(window.Polymer.android ? 0 : -1);
  readonly selected = this.focus[0];
  private level = createSignal(window.Polymer.sys.brightness);
  private pointer?: number;
  private frame = 0;

  constructor(private screen: ShellScreen, private controllers: () => void, private report: (error: unknown) => void) {}

  private async open(index: number) {
    const android = window.Polymer.android;
    if (!android) return;
    this.focus[1](index);
    this.screen.feedback?.("select");
    if (index === 3) return this.controllers();
    try {
      const settings = android.applications.find(app => app.packageName === "com.android.settings" && app.system);
      if (!settings) throw new Error("Android settings are unavailable");
      const action = shortcuts[index][2];
      if (index === 4) return await android.launchIntent(settings);
      const intent = (name: string) => "intent:#Intent;action=android.settings." + name + ";end";
      const fallback = index === 0 ? "WIFI_SETTINGS" : index === 2 ? "SOUND_SETTINGS" : "SETTINGS";
      await android.launchIntent(settings, intent(action)).catch(() => android.launchIntent(settings, intent(fallback)));
    } catch (error) {
      this.report(error);
    }
  }

  private write(value: number) {
    this.focus[1](5);
    this.level[1](Math.max(0.01, Math.min(1, value)));
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      try {
        window.Polymer.sys.brightness = this.level[0]()!;
      } catch (error) {
        this.pointer = undefined;
        this.level[1](window.Polymer.sys.brightness);
        this.report(error);
      }
    });
  }

  private step(direction: number) {
    this.screen.feedback?.(direction < 0 ? "decrease" : "increase");
    this.write((this.level[0]() ?? 0) + direction * 0.05);
  }

  handle(action: InputAction, first: boolean) {
    const index = this.selected();
    const dir = action.direction;
    if (index < 0 && !(first && dir === "up")) return false;
    const brightness = this.level[0]() != null;
    if (action.type === "activate") {
      if (index < 5) void this.open(index);
    } else if (action.type === "move") {
      if (dir === "left" || dir === "right") {
        const delta = dir === "left" ? -1 : 1;
        if (index === 5) this.step(delta);
        else this.focus[1]((index + delta + 5) % 5);
      } else if (dir === "up") {
        if (index < 0 && brightness) this.focus[1](5);
        else if (window.Polymer.android && (index < 0 || index === 5)) this.focus[1](0);
      } else this.focus[1](index < 5 && brightness ? 5 : -1);
      if (this.selected() !== index) this.screen.feedback?.("navigate");
    } else return false;
    return true;
  }

  View = () => {
    const status = useDeviceStatus();
    const [level, setLevel] = this.level;
    const update = (event: CustomEvent<number | null>) => {
      if (!this.frame && this.pointer === undefined) setLevel(event.detail);
    };
    const sys = window.Polymer.sys;
    sys.addEventListener("systembrightnesschanged", update);
    onCleanup(() => {
      cancelAnimationFrame(this.frame);
      sys.removeEventListener("systembrightnesschanged", update as EventListener);
    });
    let track!: HTMLDivElement;
    const slide = (event: PointerEvent) => {
      if (this.pointer !== event.pointerId) return;
      const rect = track.getBoundingClientRect();
      if (rect.width) this.write((event.clientX - rect.left) / rect.width);
    };
    return <>
      <Show when={window.Polymer.android}>
        <div class="quick-actions">
          <For each={shortcuts}>{(item, i) =>
            <div role="button" class="quick-action" aria-label={item[1]} onClick={() => void this.open(i())}
              data-enabled={i() === 0 && status().network?.kind === "wifi" ? "" : undefined}
              data-focus={this.selected() === i() ? "" : undefined}>
              <Glyph name={item[0]} />
            </div>
          }</For>
        </div>
      </Show>
      <Show when={level() != null}>
        <div class="brightness" data-focus={this.selected() === 5 ? "" : undefined}>
          <div role="button" aria-label="Decrease brightness" onClick={() => this.step(-1)}><Glyph name="sunrise" /></div>
          <div class="brightness-range" role="slider" aria-label="Brightness" aria-valuenow={Math.round((level() ?? 0) * 100)}
            onPointerDown={event => {
              this.pointer = event.pointerId;
              event.currentTarget.setPointerCapture(event.pointerId);
              slide(event);
            }} onPointerMove={slide} onPointerUp={event => { slide(event); this.pointer = undefined; }}
            onPointerCancel={() => this.pointer = undefined}>
            <div ref={track} class="brightness-track" style={{ "--amount": (level() ?? 0) * 100 + "%" }}>
              <div class="brightness-fill" /><div class="brightness-thumb" />
            </div>
          </div>
          <div role="button" aria-label="Increase brightness" onClick={() => this.step(1)}><Glyph name="sun" /></div>
        </div>
      </Show>
    </>;
  };
}
