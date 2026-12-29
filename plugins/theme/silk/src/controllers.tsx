import { For, Show } from "solid-js";
import type { OrderPage } from "@polymer-fe/theme-shell/order";
import { MappingMenu, type MappingBinding, type MappingHost } from "@polymer-fe/theme-shell/mapping";
import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import { sourceLabel } from "@polymer-fe/frontend/mapping";
import { padIcon } from "@polymer-fe/controller-assets/icons";
import { outlines } from "@polymer-fe/controller-assets/outlines";
import { keyGlyph } from "@polymer-fe/controller-assets/keys";
import { padFamily, padGlyph } from "@polymer-fe/controller-assets/pads";
import { targetGlyph } from "@polymer-fe/controller-assets/targets";
import { Glyph } from "./glyph";

export function PlayerSlots(props: Pick<OrderPage, "players" | "status">) {
  return <div class="player-order">
    <div class="player-instructions">
      Press a button on each controller in player order.
      {window.Polymer.controllers.availability.keyboardMouse === "available" && " Press a key to join with the keyboard."}
    </div>
    <div class="player-slots" role="list" aria-label="Player order">
      <For each={props.players} keyed={false}>{(device, i) =>
        <div class="player-slot" role="listitem" data-connected={device() ? "" : undefined}>
          <span class="player-number">Player {i + 1}</span>
          <Show when={device() && padIcon(device()!, "colour")}
            fallback={<Glyph name={device()?.id === "keyboardMouse" ? "keyboard" : "gamepad"} />}>
            {src => <img class="glyph" src={src()} />}
          </Show>
          <span class="player-label">{device()?.name ?? "Waiting"}</span>
        </div>}
      </For>
    </div>
    <Show when={props.status}><div class="player-status" role="status">{props.status}</div></Show>
  </div>;
}

export type ControllerEntry = MenuEntry & { layoutId?: string; binding?: MappingBinding; controller?: string };

export function controllerMapping(host: MappingHost, platform?: string): MenuPage {
  const controllers = window.Polymer.controllers;
  const layouts = (source: string, title: string): MenuPage => ({
    title,
    initial: Math.max(0, controllers.layouts.findIndex(layout => platform && layout.consoles.includes(platform))),
    detail: true,
    text: controllers.layouts.length ? undefined : "No controller layouts available.",
    entries: controllers.layouts.map((layout): ControllerEntry => ({
      kind: "submenu", label: layout.name, layoutId: layout.id,
      open: () => new MappingMenu(host, { source, layout }).page(),
    })),
  });
  const refresh = () => host.refresh();
  controllers.addEventListener("statechange", refresh);
  return {
    title: "Controller mapping", detail: true,
    closed: () => controllers.removeEventListener("statechange", refresh),
    get text() {
      if (!controllers.devices.length && controllers.availability.keyboardMouse !== "available") return "Connect a controller to configure its buttons.";
    },
    get entries() {
      const rows: ControllerEntry[] = [];
      if (controllers.availability.keyboardMouse === "available") rows.push({
        kind: "submenu", label: "Keyboard and mouse", controller: "keyboardMouse",
        open: () => layouts("keyboardMouse", "Keyboard and mouse"),
      });
      for (const device of controllers.devices) rows.push({
        kind: "submenu", label: device.name, controller: device.id, icon: padIcon(device, "colour"),
        open: () => layouts(device.id, device.name),
      });
      return rows;
    },
  };
}

export function ControllerIcon(props: { entry: ControllerEntry }) {
  const image = () => {
    const { binding, controller } = props.entry;
    if (binding) return targetGlyph(binding.layout, binding.key);
    if (controller && props.entry.kind === "submenu") return props.entry.icon;
  };
  const svg = () => outlines[props.entry.layoutId ?? ""]?.svg;
  return <Show when={image()} fallback={
    <Show when={svg()} fallback={<Glyph name={props.entry.controller === "keyboardMouse" ? "keyboard" : "gamepad"} />}>
      {markup => <span class="glyph controller-outline" innerHTML={markup()} />}
    </Show>
  }>{src => <img class="glyph controller-image" src={src()} />}</Show>;
}

export function BindingSource(props: { binding: MappingBinding }) {
  const image = () => {
    const { device, source } = props.binding;
    const pad = window.Polymer.controllers.devices.find(candidate => candidate.id === device);
    return padGlyph(padFamily(pad), source) ?? keyGlyph(source);
  };
  return <span class="binding-source">
    <Show when={image()}>{src => <img src={src()} />}</Show>
    <span class="primary">{sourceLabel(props.binding.source)}</span>
  </span>;
}
