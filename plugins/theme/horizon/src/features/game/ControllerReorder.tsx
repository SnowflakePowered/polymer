import { Button, Spinner, ControllerIllustration, Screen, type InputAction } from "../../ui";
import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import type { InputSourceSelector, ManagedControllerDevice } from "@polymer-fe/frontend";
import { ControllerOrder } from "@polymer-fe/frontend/controller-order";
import buttonA from "../../assets/prompts/switch/a.svg";
import buttonB from "../../assets/prompts/switch/b.svg";
import buttonL from "../../assets/prompts/switch/l.svg";
import buttonR from "../../assets/prompts/switch/r.svg";
import buttonMinus from "../../assets/prompts/switch/minus.svg";
import buttonPlus from "../../assets/prompts/switch/plus.svg";
import { padFamily, padGlyph } from "../controllers/padGlyphs";
import { keyGlyph } from "../controllers/keyGlyphs";
import controllerPro from "../../assets/switch/controller-pro.svg";
import controllerSwitch from "../../assets/switch/controller-switch.svg";
import { useShell } from "../../app/shell-context";
import { PauseDecorator } from "./PauseDecorator";
import type { PauseRelease } from "@polymer-fe/frontend/pause";
import "./ControllerReorder.css";

const GLYPHS = {
  a: { art: buttonA, pad: "button.a", key: "key.Enter" },
  b: { art: buttonB, pad: "button.b", key: "key.Escape" },
  l: { art: buttonL, pad: "button.l" },
  r: { art: buttonR, pad: "button.r" },
  minus: { art: buttonMinus, pad: "button.select" },
  plus: { art: buttonPlus, pad: "button.start" },
} as const;

const NAVIGATION_KEYS = new Set(["Escape", "Enter", "Tab", " ", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]);

export function ControllerReorder(props: { onClose?: () => void }) {
  const shell = useShell();
  const order = new ControllerOrder(window.Polymer.controllers, (shell.model.request ?? shell.model.launch?.request)?.controllerTopology.mappings ?? []);
  const [revision, setRevision] = createSignal(0);
  const [pending, setPending] = createSignal(false);
  const [configuring, setConfiguring] = createSignal(false);
  const [error, setError] = createSignal("");
  const [latest, setLatest] = createSignal<ManagedControllerDevice>();
  let leaving = false;
  let releasePause: PauseRelease | undefined;
  let content: HTMLDivElement | undefined;

  const session = () => { revision(); return order.session; };
  const players = () => { revision(); return order.players; };
  const candidates = () => { revision(); return order.candidates; };
  const availability = () => { revision(); return order.availability; };
  const discoveryActive = () => { revision(); return order.discovering; };
  const lesserGroup = () => { revision(); return order.lesserGroup; };
  const groups = () => order.groups;
  const controllerAt = (index: number) => { revision(); return order.controllerAt(index); };
  const slots = () => { revision(); return order.slots; };
  const isPairing = (candidate: ManagedControllerDevice) => candidate.pairing === true;
  const fail = (reason: unknown) => setError(reason instanceof Error ? reason.message : String(reason));
  const join = (source: InputSourceSelector) => order.join(source).catch(fail);

  const closeOverlay = () => {
    if (props.onClose) props.onClose();
    else {
      shell.setModel("pauseOpen", false);
      shell.navigate(shell.gamePath("play"), true);
    }
  };

  const commit = async () => {
    if (leaving) return;
    leaving = true;
    setPending(true);
    setConfiguring(true);
    try {
      await new Promise<void>((resolve) => {
        requestAnimationFrame(() => setTimeout(resolve, 0));
      });
      await order.commit();
      await releasePause?.();
      closeOverlay();
    } catch (reason) {
      leaving = false;
      setPending(false);
      setConfiguring(false);
      fail(reason);
    }
  };

  const connect = async (candidate: ManagedControllerDevice) => {
    setPending(true);
    setError("");
    try {
      await order.connect(candidate.id);
    } catch (reason) {
      fail(reason);
    } finally {
      setPending(false);
    }
  };

  onMount(() => {
    let known = new Set<string>();
    const changed = () => {
      const connected = order.players.flatMap((player) => player.controller ? [player.controller] : []);
      const joined = connected.filter((controller) => !known.has(controller.id)).at(-1);
      if (joined) setLatest(joined);
      known = new Set(connected.map((controller) => controller.id));
      setRevision((value) => value + 1);
    };
    const failed = (event: Event) => fail((event as CustomEvent<unknown>).detail);
    order.addEventListener("change", changed);
    order.addEventListener("error", failed);
    void order.start().then(() => requestAnimationFrame(() => content?.querySelector<HTMLElement>(".horizon-order-main")?.focus()), fail);
    onCleanup(() => {
      order.removeEventListener("change", changed);
      order.removeEventListener("error", failed);
      order.dispose();
    });
  });

  const Glyph = (props: { button: keyof typeof GLYPHS }) => {
    const glyph: { art: string; pad: string; key?: string } = GLYPHS[props.button];
    const key = () => latest()?.id === "keyboardMouse" && glyph.key ? keyGlyph(glyph.key) : undefined;
    const source = () => {
      const controller = latest();
      if (!controller) return glyph.art;
      if (controller.id === "keyboardMouse") return key() ?? glyph.art;
      return padGlyph(padFamily(controller), glyph.pad) ?? glyph.art;
    };
    return <img class="hz-button-glyph" data-key={!!key() || undefined} src={source()} alt={props.button.toUpperCase()} />;
  };

  return <PauseDecorator releaseRef={(release) => { releasePause = release; }}>
    <Screen class="horizon-order-screen" hints={[]} onAction={(action: InputAction) => {
      if (action.type === "back") {
        if (!pending()) void commit();
        return true;
      }
      if (action.type !== "activate" || pending() || !session()) return false;
      const enter = action.event instanceof KeyboardEvent && action.event.key === "Enter";
      if (!enter && document.activeElement?.closest("button") && content?.contains(document.activeElement)) return false;
      void commit();
      return true;
    }}>
      <div ref={content} class="horizon-order-content" onKeyDown={(event: KeyboardEvent) => {
        if (!NAVIGATION_KEYS.has(event.key) && !event.repeat && session() && !pending()
          && !players().some((player) => player.controller?.id === "keyboardMouse")) {
          void join({ kind: "keyboardMouse" });
        }
      }}>
        <h1 class="horizon-order-visually-hidden">Change Grip/Order</h1>
        <Show when={!configuring()} fallback={
          <section class="horizon-order-configuring" role="status" aria-live="polite">
            <Spinner label="Configuring controllers" />
            <h2>Configuring Controllers</h2>
            <p>Applying the new controller configuration…</p>
          </section>
        }>
        <header class="horizon-order-band" />

        <section class="horizon-order-main" tabindex="-1" data-input-default>
          <p class="horizon-order-join-prompt">Press <Glyph button="l" /> + <Glyph button="r" /> on the controller you want to use</p>
          <Show when={groups().length > 1}>
            <div class="horizon-order-lesser-groups">
              <For each={groups().slice(1)}>{(group) => <Button
                type="button"
                class="horizon-order-lesser"
                classList={{ selected: lesserGroup() === group[0].target.group }}
                aria-pressed={lesserGroup() === group[0].target.group}
                aria-label={`Connect ${group[0].target.group} controllers`}
                onClick={() => order.setLesserGroup(lesserGroup() === group[0].target.group ? null : group[0].target.group)}
              >
                <For each={group}>{(mapping) => <span
                  data-connected={!!controllerAt(mapping.gamepad) || undefined}
                  title={controllerAt(mapping.gamepad)?.name ?? `${mapping.target.group} ${mapping.target.port + 1}`}
                >{mapping.target.port + 1}</span>}</For>
              </Button>}</For>
            </div>
          </Show>
          <section class="horizon-order-players" aria-label="Player order" data-inactive={lesserGroup() !== null || undefined} style={{ "--horizon-order-columns": Math.min(slots().length, 4) }}>
            <For each={slots()}>{(index, position) => <div class="horizon-order-slot" data-connected={!!controllerAt(index) || undefined}>
              <span class="horizon-order-player-lights" aria-label={`Player ${position() + 1}`}>
                <For each={[0, 1, 2, 3]}>{(light) => <i data-lit={(!!controllerAt(index) && light <= position() % 4) || undefined} />}</For>
              </span>
              <Show when={controllerAt(index)} fallback={<span class="horizon-order-player-number">{position() + 1}</span>}>{(controller) => <>
                <ControllerIllustration kind={({ LeftHalf: "left", RightHalf: "right", Whole: "pro" } as const)[controller().role]} label={controller().name} />
                <strong>{controller().name}</strong>
              </>}</Show>
              <span class="horizon-order-battery">
                <Show when={controllerAt(index)?.battery?.level != null ? controllerAt(index)!.battery as { level: number; charging: boolean } : null}>{(battery) => <span
                  data-low={battery().level <= 20 || undefined}
                  data-charging={battery().charging || undefined}
                  aria-label={`Battery ${battery().level}%${battery().charging ? ", charging" : ""}`}
                ><i style={{ width: `${battery().level}%` }} /></span>}</Show>
              </span>
            </div>}</For>
          </section>

          <Show when={candidates().length > 0}>
            <section class="horizon-order-unassigned" aria-label="Discovered controllers">
              <span>Discovered:</span>
              <For each={candidates()}>{(candidate) => <Button
                type="button"
                classList={{ pairing: isPairing(candidate) }}
                aria-busy={isPairing(candidate)}
                disabled={pending() || isPairing(candidate)}
                onClick={() => void connect(candidate)}
              >
                <img src={controllerPro} alt="" /><span>{candidate.name}</span>
                <Show when={isPairing(candidate)}><Spinner label="Pairing" /></Show>
              </Button>}</For>
            </section>
          </Show>

          <Show when={!session()}><p class="horizon-order-loading">{error() || "Preparing controllers…"}</p></Show>
          <Show when={error() && session()}><p class="horizon-order-error" role="alert">{error()}</p></Show>
          <p class="horizon-order-ready" data-disabled={!session() || pending() || undefined}>
            Press <Glyph button="a" /> when you're ready
          </p>
        </section>

        <footer class="horizon-order-footer">
          <div class="horizon-order-radio-status" aria-label="Controller connection availability">
            <span classList={{ unavailable: availability().osBle === "unavailable" }}><img src={controllerSwitch} alt="" /> Bluetooth</span>
            <span classList={{ unavailable: availability().winUsb === "unavailable" }}><img src={controllerPro} alt="" /> USB receiver</span>
            <Show when={discoveryActive()}><strong><i /> Searching</strong></Show>
          </div>
          <div class="horizon-order-help"><span><Glyph button="minus" /><Glyph button="plus" /></span> Controller Not Connecting</div>
          <Button type="button" class="horizon-order-back" onClick={() => void commit()}><Glyph button="b" /> Back</Button>
        </footer>
        </Show>
      </div>
    </Screen>
  </PauseDecorator>;
}
