import { Show } from "solid-js";
import type { PluginPackage } from "@polymer-fe/frontend";
import { ActionRow, DetailList, SettingRow, Toggle } from "../../ui";
import { ManagementIcon } from "../storage/ManagementRow";
import type { usePackages } from "./packages";

export function PackageDetails(props: {
  item: PluginPackage; icon?: string | null; manager: ReturnType<typeof usePackages>;
  back(): void; resources(): void;
}) {
  const item = () => props.item;
  const api = props.manager;
  const installed = () => item().installed ?? item().loaded;
  return <section class="horizon-package-info">
    <ActionRow onClick={props.back}>Back to list</ActionRow>
    <div class="horizon-package-title">
      <ManagementIcon src={props.icon} fallback={item().kind === "resource" ? "storage" : "settings"} />
      <div><h2>{item().name}</h2><small>{[item().category || item().class, item().authors.join(", ")].filter(Boolean).join(" · ")}</small></div>
    </div>
    <Show when={item().description}><p class="hz-description">{item().description}</p></Show>
    <DetailList items={[
      ...installed() ? [{ label: "Installed", value: installed() }] : [],
      ...item().latest && item().latest !== installed() ? [{ label: "Available", value: item().latest }] : [],
      ...item().repository ? [{ label: "Repository", value: item().repository }] : [],
      ...item().owner ? [{ label: "Provider", value: item().owner }] : [],
    ]} />
    <Show when={item().external}><p class="hz-description">Loaded from a local plugin folder. Manage its files outside Polymer.</p></Show>
    <Show when={item().executable}><p class="hz-description">This resource contains native code.</p></Show>
    <Show when={!item().external && item().latest && (!installed() || item().updateAvailable)}>
      <ActionRow next disabled={!!api.busy()} description={item().newPermissions.length ? "New permissions require approval" : undefined}
        onClick={() => void api.install(item())}>{installed() ? "Update" : "Install"}</ActionRow>
    </Show>
    <Show when={item().hasResources}><ActionRow next onClick={props.resources}>Manage resources</ActionRow></Show>
    <Show when={item().installed && !item().external}>
      <Show when={item().kind === "plugin" || (item().managed && item().latest)}>
        <SettingRow><Toggle label="Automatic updates" checked={item().autoUpdate} readOnly={!!api.busy()}
          onCheckedChange={enabled => void api.autoUpdate(item(), enabled)} /></SettingRow>
      </Show>
      <Show when={item().id !== "horizon"}>
        <ActionRow appearance="danger" disabled={!!api.busy()} onClick={() => api.remove(item())}>Remove</ActionRow>
      </Show>
    </Show>
  </section>;
}
