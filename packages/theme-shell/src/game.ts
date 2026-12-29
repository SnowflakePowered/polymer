import type { AchievementUnlock, LaunchInstance, LaunchRequest } from "@polymer-fe/frontend";
import { errorMessage } from "@polymer-fe/frontend/format";
import { SCREEN_LAYOUTS, type GameLauncher, type LaunchDownload, type LaunchIssueKind, type ScreenLayout as DualScreenLayout } from "@polymer-fe/frontend/launch";
import type { NavigationRouter } from "@polymer-fe/frontend/navigation";
import type { PlatformShaders, ShaderTarget } from "@polymer-fe/frontend/shaders";
import { Overlay, type MenuStyle, type ShellScreen } from "./menu";

export { SCREEN_LAYOUTS };

const WII_U_SCREEN_LAYOUTS = { ...SCREEN_LAYOUTS, tv: "TV only", gamepad: "GamePad only" } as const;
export type ScreenLayout = keyof typeof WII_U_SCREEN_LAYOUTS;
export type ScreenPreferences = { screens: ScreenLayout; wiiUScreens: ScreenLayout };

type Layout = Readonly<{ aspect: number; frame: string; top: string; bottom: string; mirror?: string }>;

function screenLayouts(top: number, bottom: number, height: number): Record<DualScreenLayout, Layout> {
  const width = bottom / top * 100;
  return {
    stacked: {
      aspect: top / (2 * height), frame: "grid-template-rows:1fr 1fr;grid-template-columns:1fr",
      top: "grid-row:1;grid-column:1", bottom: `grid-row:2;grid-column:1;width:${width}%;justify-self:center`,
    },
    "side-by-side": {
      aspect: (top + bottom) / height, frame: `grid-template-rows:1fr;grid-template-columns:${top}fr ${bottom}fr`,
      top: "grid-row:1;grid-column:1", bottom: "grid-row:1;grid-column:2",
    },
    hybrid: {
      aspect: top * 1.5 / height, frame: "grid-template-rows:1fr 1fr;grid-template-columns:2fr 1fr",
      top: "grid-row:1 / 3;grid-column:1", bottom: `grid-row:2;grid-column:2;width:${width}%;justify-self:start`, mirror: "grid-row:1;grid-column:2",
    },
  };
}

const THREE_DS_LAYOUTS = screenLayouts(5, 4, 3);
const WII_U_LAYOUTS: Record<ScreenLayout, Layout> = {
  ...screenLayouts(16, 16, 9),
  tv: { aspect: 16 / 9, frame: "grid-template:1fr / 1fr", top: "", bottom: "display:none" },
  gamepad: { aspect: 16 / 9, frame: "grid-template:1fr / 1fr", top: "display:none", bottom: "" },
};
const SCREEN = "display:block;background:transparent;width:100%;height:100%;min-width:0;min-height:0;object-fit:cover;object-position:center";

export type GameCover = Readonly<{ node: HTMLElement; reveal(): void; dispose(): void }>;

export type GameHost = Readonly<{
  launcher: GameLauncher;
  shaders: PlatformShaders;
  style: MenuStyle;
  started(instance: LaunchInstance): void;
  achievement?(unlock: AchievementUnlock): void;
  issue?(kind: LaunchIssueKind, message: string): void;
  finished(error?: string): void;
}>;

export class DownloadOverlay extends Overlay {
  private label = document.createElement("div");
  private frame = 0;

  constructor(screen: ShellScreen, style: MenuStyle, router: NavigationRouter, host: HTMLElement) {
    super(screen, style, router, host, () => cancelAnimationFrame(this.frame));
    const panel = style.panel(Math.min(screen.width * 0.85, style.text.size * 16));
    panel.style.cssText += `;align-items:center;gap:0.8em;padding:1.25em;text-align:center;${style.font(style.text)}`;
    panel.setAttribute("role", "status");
    const spinner = document.createElement("div");
    spinner.style.cssText = "width:1.5em;height:1.5em;border:0.15em solid currentColor;border-right-color:transparent;border-radius:50%";
    panel.append(spinner, this.label);
    this.node.appendChild(panel);
    const spin = (time: number) => {
      spinner.style.transform = `rotate(${time * 0.4}deg)`;
      this.frame = requestAnimationFrame(spin);
    };
    this.frame = requestAnimationFrame(spin);
  }

  protected handle() { return true; }

  update(progress: LaunchDownload) {
    this.label.textContent = `${progress.label}${progress.percent === null ? "…" : ` · ${progress.percent}%`}`;
  }
}

export class GameView {
  readonly node = document.createElement("div");
  private surfaces = new Map<number, HTMLElement>();
  private target: HTMLElement | undefined;
  private group: HTMLElement | undefined;
  private mirror: HTMLElement | undefined;
  readonly screenLayouts;
  readonly layoutPreference: keyof ScreenPreferences;
  private readonly layouts: Partial<Record<ScreenLayout, Layout>>;
  private screens: ScreenLayout;
  readonly platform: string;
  private fit = () => this.layout();
  private loading = document.createElement("div");
  private cover?: GameCover;
  private unwatch = () => {};
  private cancelled = false;
  instance: LaunchInstance | null = null;

  constructor(private host: GameHost, parent: HTMLElement, title: string, request: LaunchRequest, preferences: ScreenPreferences) {
    this.platform = request.machine;
    const wiiU = this.platform === "NINTENDO_WIIU";
    this.layoutPreference = wiiU ? "wiiUScreens" : "screens";
    this.layouts = wiiU ? WII_U_LAYOUTS : THREE_DS_LAYOUTS;
    this.screenLayouts = wiiU ? WII_U_SCREEN_LAYOUTS : SCREEN_LAYOUTS;
    const screens = preferences[this.layoutPreference];
    this.screens = Object.hasOwn(this.screenLayouts, screens) ? screens : "stacked";
    this.node.style.cssText = "position:absolute;inset:0;background:#000";
    if (request.surfaces.length > 1) this.dualScreen();
    else this.target = this.surface(request.surfaces[0]?.index ?? 0, "position:absolute;inset:0;width:100%;height:100%;object-fit:contain");
    const { style } = host;
    this.loading.style.cssText = `position:absolute;inset:0;display:flex;align-items:center;justify-content:center;background:#000;${style.font(style.title)}`;
    this.loading.textContent = `LAUNCHING ${title.toUpperCase()}`;
    this.node.appendChild(this.loading);
    parent.appendChild(this.node);
  }

  private surface(index: number, css: string, container: HTMLElement = this.node) {
    const surface = document.createElement("tracked-surface");
    surface.setAttribute("src", String(index));
    surface.style.cssText = `display:block;background:transparent;${css}`;
    container.appendChild(surface);
    this.surfaces.set(index, surface);
    return surface;
  }

  get dual() {
    return this.group !== undefined;
  }

  get screenLayout() {
    return this.screens;
  }

  set screenLayout(screens: ScreenLayout) {
    this.screens = screens;
    this.layout();
  }

  private dualScreen() {
    const group = this.group = document.createElement("tracked-surface-group");
    this.node.appendChild(group);
    this.surface(0, "", group);
    this.surface(1, "", group);
    this.target = group;
    this.layout();
    window.addEventListener("resize", this.fit);
  }

  private layout() {
    const group = this.group;
    if (!group) return;
    const layout = this.layouts[this.screens] ?? THREE_DS_LAYOUTS.stacked;
    const width = Math.min(innerWidth, innerHeight * layout.aspect), height = width / layout.aspect;
    group.style.cssText = `position:absolute;left:${(innerWidth - width) / 2}px;top:${(innerHeight - height) / 2}px;width:${width}px;height:${height}px;display:grid;${layout.frame}`;
    this.surfaces.get(0)!.style.cssText = `${SCREEN};${layout.top}`;
    this.surfaces.get(1)!.style.cssText = `${SCREEN};${layout.bottom}`;
    if (layout.mirror) {
      if (!this.mirror) {
        this.mirror = document.createElement("tracked-surface");
        this.mirror.setAttribute("src", "0");
        group.appendChild(this.mirror);
      }
      this.mirror.style.cssText = `${SCREEN};${layout.mirror}`;
    } else {
      this.mirror?.remove();
      this.mirror = undefined;
    }
  }

  async launch(request: LaunchRequest, cover?: GameCover) {
    try {
      if (cover) {
        this.cover = cover;
        this.node.style.background = "transparent";
        this.loading.remove();
        this.node.appendChild(cover.node);
      }
      const instance = await this.host.launcher.start(request, index => this.surfaces.get(index), () => this.cancelled);
      if (instance) this.attach(instance);
    } catch (error) {
      this.host.finished(errorMessage(error));
    }
  }

  attach(instance: LaunchInstance) {
    this.instance = instance;
    this.unwatch = this.host.launcher.watch(instance, {
      ready: () => {
        this.node.style.background = "#000";
        if (this.cover) this.cover.reveal();
        else this.loading.remove();
        this.host.started(instance);
        const platform = instance.request.machine ?? this.platform;
        void this.host.shaders.start(platform, () => this.target as unknown as ShaderTarget | undefined).catch(error => console.warn("es: shader failed", error));
      },
      audio: () => {},
      surfaces: () => {},
      achievement: unlock => this.host.achievement?.(unlock),
      issue: (kind, message) => this.host.issue?.(kind, message),
      finished: error => {
        this.host.shaders.stop();
        this.host.finished(error);
      },
    });
  }

  dispose() {
    window.removeEventListener("resize", this.fit);
    this.cancelled = true;
    this.cover?.dispose();
    this.unwatch();
    this.node.remove();
  }
}
