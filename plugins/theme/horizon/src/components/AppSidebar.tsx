import { createSignal } from "solid-js";
import { NavigationRail, useNavigation } from "../ui";
import { useNavigate, useLocation } from "@solidjs/router";
import { css } from "../../styled-system/css";
import { useShell } from "../app/shell-context";
import { platformArt } from "../features/home/platform-art";
import { SidebarJobs } from "./notifications/SidebarJobs";
import { AvatarButton } from "./AvatarButton";
import { useSaveProfiles } from "../features/saves/SaveProfiles";
import { SidebarButton } from "./SidebarButton";

const rail = css({
  position: "relative", zIndex: "20", width: "7rem", height: "100%", flex: "none",
  "@media (max-width: 720px)": { width: "5rem" },
});
const panel = css({
  "--hz-brand": "var(--hz-colors-brand)",
  position: "absolute", top: "0", bottom: "0", left: "0", zIndex: "1", display: "flex", width: "100%", flexDirection: "column", alignItems: "center",
  paddingTop: "2rem", paddingBottom: "5.9rem", color: "onBrand", bg: "brand", overflowX: "hidden", overflowY: "auto", transition: "width var(--hz-motion) var(--hz-ease)",
  "@media (max-height: 600px)": { paddingTop: "1rem", paddingBottom: "1rem" },
  "[data-expanded] > &": { width: "max(100%, 38.5vw)", alignItems: "stretch", "& .horizon-avatar": { marginInline: "1.6rem" } },
});
const scrim = css({
  position: "fixed", inset: "0", zIndex: "0", bg: "rgb(0 0 0 / 35%)", backdropFilter: "blur(24px)", opacity: "0", pointerEvents: "none", transition: "opacity var(--hz-motion) var(--hz-ease)",
  "[data-expanded] > &": { opacity: "1" },
});
const spacer = css({ display: "flex", minHeight: "1rem", flex: "1", alignItems: "center", justifyContent: "center" });
const nav = css({
  display: "flex", flex: "none", flexDirection: "column", alignItems: "center", gap: "0.85rem",
  "[data-expanded] &": { alignItems: "stretch", gap: "0" },
});

export function AppSidebar() {
  const shell = useShell();
  const platformColor = () => {
    const platforms = shell.model.libraryQuery.platforms;
    return platforms.length === 1 ? platformArt(platforms[0]).color : undefined;
  };
  const navigate = useNavigate();
  const profiles = useSaveProfiles();
  const navigation = useNavigation();
  const location = useLocation();
  const [expanded, setExpanded] = createSignal(false);
  let root!: HTMLElement, pointer = false;
  let pickerTrigger: Element | null = null;
  const open = (path: string) => {
    setExpanded(false);
    if (root.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
    navigate(path);
    requestAnimationFrame(() => {
      if (location.pathname !== path || navigation.hasOverlay()) return;
      const page = root.parentElement?.querySelector<HTMLElement>("main");
      if (!page || page.contains(document.activeElement)) return;
      const preferred = page.querySelector<HTMLElement>("[data-input-default], .horizon-game-tile[aria-current='true'], .hz-categories [aria-current='true']");
      (preferred ?? navigation.items(page)[0])?.focus();
    });
  };
  return <NavigationRail ref={root} class={rail} aria-label="Horizon navigation" data-expanded={expanded() || undefined}
    inert={location.pathname === "/details"} aria-hidden={location.pathname === "/details" ? "true" : undefined}
    onMouseDown={() => { pointer = true; setTimeout(() => pointer = false); }}
    onFocusIn={event => {
      const restored = event.target === pickerTrigger;
      pickerTrigger = null;
      if (pointer) return;
      const current = root.querySelector<HTMLElement>("[aria-current='page']");
      if (!restored && !expanded() && current && event.target !== current) current.focus();
      setExpanded(true);
    }} onFocusOut={event => {
      if (event.relatedTarget instanceof Node && root.contains(event.relatedTarget)) return;
      queueMicrotask(() => setExpanded(root.contains(document.activeElement)));
    }}>
    <div class={scrim} />
    <div class={panel} style={{ "--hz-colors-brand": platformColor() }}>
      <AvatarButton onOpen={() => open("/accounts")} />
      <div class={spacer}><SidebarJobs /></div>
      <nav class={nav} aria-label="Library sections">
        <SidebarButton icon="library" iconSize={42} label="Library" active={location.pathname === "/"} onClick={() => open("/")} />
        <SidebarButton icon="saves" iconSize={42} label="Saves" active={location.pathname === "/saves"} onClick={() => { pickerTrigger = document.activeElement; profiles.pick(); }} />
        <SidebarButton icon="storage" iconSize={42} label="System Storage" active={location.pathname === "/storage"} onClick={() => open("/storage")} />
        <SidebarButton icon="gamepad" iconSize={42} label="Controllers" active={location.pathname === "/controllers"} onClick={() => open("/controllers")} />
        <SidebarButton icon="user" iconSize={42} label="Accounts" active={location.pathname === "/accounts"} onClick={() => open("/accounts")} />
        <SidebarButton icon="settings" iconSize={44} label="Settings" active={location.pathname === "/settings"} onClick={() => open("/settings")} />
      </nav>
    </div>
  </NavigationRail>;
}
