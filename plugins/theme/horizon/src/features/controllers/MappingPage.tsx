import { Index, Match, Show, Switch, createEffect, createMemo, createSignal, on } from "solid-js";
import type { InputLayout, ManagedControllerDevice, ProjectionMode } from "@polymer-fe/frontend";
import { MappingEditor } from "@polymer-fe/solid/mapping";
import { useControllerDevices } from "@polymer-fe/solid/settings";
import { Button, EmptyState, Icon, Screen, ScreenHeader, Select, SettingRow, Spinner } from "../../ui";
import { useShell } from "../../app/shell-context";
import { LayoutPicker } from "./LayoutPicker";
import { MappingGuide } from "./MappingGuide";
import "./MappingPage.css";

const KEYBOARD = "keyboardMouse";

function Configuration(props: { layout: InputLayout; device?: ManagedControllerDevice; onDone(): void }) {
  const deviceId = props.device?.id;
  const editor = new MappingEditor(() => ({
    kind: "source", source: deviceId ? { kind: "device", deviceId } : { kind: "keyboardMouse" },
  }), () => props.layout, () => !!deviceId);
  return <div class="horizon-mapping-editing">
    <div class="horizon-mapping-guide">
      <Show when={!editor.mapping() && !editor.error()}><Spinner label="Loading mapping" /></Show>
      <MappingGuide editor={editor} layout={props.layout} device={props.device} />
    </div>
    <div class="horizon-mapping-editing-actions">
      <Show when={props.device}>
        <SettingRow><Select label="Button layout" placeholder="Default" disabled={!editor.mapping()} value={editor.mapping()?.mode ?? null} items={[{ value: "name", label: "Match names" }, { value: "position", label: "Match positions" }]} onValueChange={mode => editor.setMode(mode as ProjectionMode | null)} /></SettingRow>
      </Show>
      <Button disabled={!editor.customized()} onClick={editor.reset}>Reset to default</Button>
      <Button data-input-default onClick={props.onDone}>Done</Button>
    </div>
  </div>;
}

export function MappingPage() {
  const shell = useShell();
  const controllers = window.Polymer.controllers;
  const devices = useControllerDevices();
  const [step, setStep] = createSignal<"device" | "layout" | "configuration">("device");
  const [source, setSource] = createSignal(controllers.availability.keyboardMouse === "available" ? KEYBOARD : devices()[0]?.id);
  const [layoutId, setLayoutId] = createSignal(controllers.layouts[0]?.id);
  const [query, setQuery] = createSignal("");
  const layout = createMemo(() => controllers.layouts.find(item => item.id === layoutId()));
  const device = () => devices().find(item => item.id === source());
  const deviceName = () => source() === KEYBOARD ? "Keyboard & Mouse" : device()?.name;
  const sources = createMemo(() => [
    ...controllers.availability.keyboardMouse === "available" ? [{ id: KEYBOARD, name: "Keyboard & Mouse", status: "" }] : [],
    ...devices().map(item => ({ id: item.id, name: item.name, status: item.connected ? "Connected" : "Not connected" })),
  ]);
  let root!: HTMLDivElement, layoutScroll = 0;
  createEffect(on(step, () => queueMicrotask(() => {
    const target = root.querySelector<HTMLElement>("[data-input-default]") ?? root.querySelector<HTMLElement>("button, input");
    target?.focus();
  })));
  const back = () => {
    if (step() === "configuration") setStep("layout");
    else if (step() === "layout") setStep("device");
    else shell.navigate("/controllers");
  };
  return <div ref={root} class="horizon-mapping-shell"><Screen class="horizon-mapping-screen" hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]}
    onAction={action => { if (action.type !== "back") return false; back(); return true; }}>
    <ScreenHeader title={{ device: "Button Mapping", layout: "Select Layout", configuration: "Change Button Mapping" }[step()]}
      description={step() === "device" ? "Select a device" : [deviceName(), step() === "configuration" && layout()?.name].filter(Boolean).join(" · ")}
      icon={<Icon name="gamepad" class="horizon-mapping-icon" strokeWidth={1.4} />} />
    <Switch>
      <Match when={step() === "device"}>
        <nav class="horizon-mapping-sources" aria-label="Devices">
          <Index each={sources()} fallback={<EmptyState title="No devices available" description="Connect a controller to configure its buttons." />}>{item =>
            <button type="button" data-select-ring data-input-default={item().id === source() ? "" : undefined}
              onClick={() => { setSource(item().id); setQuery(""); layoutScroll = 0; setStep("layout"); }}>
              <Icon name={item().id === KEYBOARD ? "keyboard" : "gamepad"} />
              <span>{item().name}</span><small>{item().status}</small>
            </button>}
          </Index>
        </nav>
      </Match>
      <Match when={step() === "layout"}>
        <LayoutPicker layouts={controllers.layouts} value={layoutId()} query={query()} onQuery={setQuery}
          scrollTop={layoutScroll} onValueChange={setLayoutId} onSelect={(id, scrollTop) => { layoutScroll = scrollTop; setLayoutId(id); setStep("configuration"); }} />
      </Match>
      <Match when={step() === "configuration" && layout()}>{current =>
        <Show when={source() === KEYBOARD || device()} fallback={<EmptyState title="Device unavailable" description="Reconnect the device or go back to choose another one." />}>
          <Configuration layout={current()} device={device()} onDone={back} />
        </Show>}
      </Match>
    </Switch>
  </Screen></div>;
}
