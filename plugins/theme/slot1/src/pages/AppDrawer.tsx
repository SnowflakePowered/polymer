import { For, createEffect, createSignal, onSettled } from "solid-js";
import type { AndroidApi, ApplicationInfo } from "@polymer-fe/frontend";
import { useInputScope } from "@polymer-fe/solid/navigation";
import { useShell } from "../app/shell";
import { ActionButton } from "../ui/controls";
import { useSounds } from "../ui/sounds";
import "../ui/apps.css";

export function AppDrawer(props: { android: AndroidApi; onClose(): void }) {
  const shell = useShell();
  const sounds = useSounds();
  const android = props.android;
  const [apps, setApps] = createSignal<readonly ApplicationInfo[]>([]);
  const [scale, setScale] = createSignal(1);
  let root!: HTMLDivElement, panel!: HTMLElement, scroll!: HTMLDivElement;
  let closing = false;
  let press: { id: number; y: number; top: number } | undefined;

  const refresh = () => {
    try {
      setApps([...android.applications].sort((a, b) => a.label.localeCompare(b.label)));
    } catch (error) {
      shell.fail(error);
    }
  };
  const close = () => {
    if (closing) return;
    closing = true;
    root.animate({ backgroundColor: ["rgba(0,0,0,.6)", "transparent"] }, { duration: 300, easing: "ease-out", fill: "forwards" });
    const slide = panel.animate({ transform: ["translateY(0)", "translateY(100vh)"] }, { duration: 300, easing: "cubic-bezier(.16,1,.3,1)", fill: "forwards" });
    slide.onfinish = props.onClose;
  };
  const launch = (app: ApplicationInfo) => {
    if (closing) return;
    sounds.play("click");
    void android.launchIntent(app).catch(shell.fail);
  };
  useInputScope(() => ({ root, overlay: true, navigation: true, handle: action => {
    if (closing) return true;
    if (action.type !== "back") return false;
    close();
    return true;
  } }));
  onSettled(() => {
    sounds.play("open");
    refresh();
    const resize = () => setScale(Math.min(window.innerWidth / 1920, window.innerHeight / 1080));
    resize();
    window.addEventListener("resize", resize);
    android.addEventListener("applicationschanged", refresh);
    return () => {
      window.removeEventListener("resize", resize);
      android.removeEventListener("applicationschanged", refresh);
    };
  });
  createEffect(apps, () => {
    const frame = requestAnimationFrame(() => {
      scroll.scrollTop = 0;
      root.querySelector<HTMLButtonElement>("button")?.focus();
    });
    return () => cancelAnimationFrame(frame);
  });
  createEffect(() => [apps(), shell.state.font, scale()], () => {
    let frame = requestAnimationFrame(function measure(start) {
      if (!scroll.clientWidth) {
        frame = requestAnimationFrame(measure);
        return;
      }
      const unit = scale();
      const marquees: { label: HTMLElement; period: number }[] = [];
      for (const label of scroll.querySelectorAll<HTMLElement>(".sk-app-label")) {
        label.scrollLeft = 0;
        const width = label.firstElementChild!.getBoundingClientRect().width;
        if (width > label.clientWidth) marquees.push({ label, period: 1.5 + (width / unit + 80) / 60 });
      }
      if (!marquees.length) return;
      frame = requestAnimationFrame(function tick(now) {
        const elapsed = (now - start) / 1000;
        for (const { label, period } of marquees) label.scrollLeft = Math.max(0, elapsed % period - 1.5) * 60 * unit;
        frame = requestAnimationFrame(tick);
      });
    });
    return () => cancelAnimationFrame(frame);
  });

  return <div ref={root} class="sk-apps" role="dialog" aria-modal="true" aria-label="Apps">
    <section ref={panel} class="sk-apps-panel">
      <div ref={scroll} class="sk-apps-scroll"
        onPointerDown={event => { press = { id: event.pointerId, y: event.clientY, top: scroll.scrollTop }; }}
        onPointerMove={event => {
          if (!press || press.id !== event.pointerId) return;
          const delta = press.y - event.clientY;
          if (!scroll.hasPointerCapture(press.id)) {
            if (Math.abs(delta) < 10 * scale()) return;
            scroll.setPointerCapture(press.id);
          }
          scroll.scrollTop = press.top + delta;
        }}
        onPointerUp={() => { press = undefined; }} onPointerCancel={() => { press = undefined; }}>
        <div class="sk-apps-grid">
          <For each={apps()}>{app => <button type="button" class="sk-app" onClick={() => launch(app)}>
            <img src={app.icon} alt="" draggable={false} />
            <span class="sk-app-label"><span>{app.label}<span aria-hidden="true">{app.label}</span></span></span>
          </button>}</For>
        </div>
      </div>
      <ActionButton class="sk-apps-close" action="back" tone="red" label="Close" focusable onClick={close} />
    </section>
  </div>;
}
