import { Match, Show, Switch, createSignal } from "solid-js";
import { useSystemKeyboard } from "@polymer-fe/solid/settings";
import { css } from "../../../styled-system/css";
import { Screen, ScreenHeader, Section, SettingRow, Select, Toggle, Icon, ActionRow } from "../../ui";
import { useShell } from "../../app/shell-context";
import { SettingsLayout } from "./SettingsLayout";
import { KeySettings } from "./KeySettings";
import { PlatformSettings } from "./PlatformSettings";
import { PluginManager } from "../plugins/PluginManager";
import { PluginSettings } from "./PluginSettings";
import { SourceSettings } from "./SourceSettings";

const headerIcon = css({ width: "2.4rem", height: "2.4rem", flex: "none" });

export function SettingsPage() {
  const shell = useShell();
  const keyboard = useSystemKeyboard(error => shell.setModel(state => { state.error = String(error); }));
  const [category, setCategory] = createSignal("themes");
  const [managing, setManaging] = createSignal(false);
  const closeManager = () => {
    setManaging(false);
    requestAnimationFrame(() => document.querySelector<HTMLElement>("[data-manage-plugins]")?.focus());
  };
  return <Show when={!managing()} fallback={<PluginManager onClose={closeManager} />}><Screen class="horizon-settings" hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]} onAction={action => { if (action.type !== "back") return false; shell.leavePage(); return true; }}>
    <ScreenHeader title="Settings" icon={<Icon name="settings" class={headerIcon} strokeWidth={1.4} />} />
    <SettingsLayout label="Settings categories" value={category()} items={[{ value: "themes", label: "Appearance" }, { value: "platforms", label: "Platforms" }, { value: "sources", label: "Library folders" }, { value: "firmware", label: "Firmware" }, { value: "keys", label: "Keys" }, { value: "plugins", label: "Plugins" }]} onValueChange={setCategory} autoFocus>
      <Switch>
        <Match when={category() === "themes"}>
          <Section title="Appearance">
            <SettingRow><Toggle label="System keyboard" checked={keyboard.enabled()} onCheckedChange={keyboard.change} /></SettingRow>
            <SettingRow>
              <Toggle label="Dark mode" checked={shell.model.colorMode === "dark"} onCheckedChange={checked => shell.setModel(state => { state.colorMode = checked ? "dark" : "light"; })} />
            </SettingRow>
            <SettingRow>
              <Select label="Cursor style" value={shell.model.cursorStyle} items={[{ value: "switch1", label: "Switch 1" }, { value: "switch2", label: "Switch 2" }]}
                onValueChange={value => { if (value === "switch1" || value === "switch2") shell.setModel(state => { state.cursorStyle = value; }); }} />
            </SettingRow>
            <SettingRow>
              <Toggle label="Moire background" checked={shell.model.moireBackground} onCheckedChange={checked => shell.setModel(state => { state.moireBackground = checked; })} />
            </SettingRow>
            <ActionRow next onClick={() => void window.Polymer.plugin.pickTheme().catch(error => console.warn("horizon: switch theme", error))}>Switch Polymer theme</ActionRow>
          </Section>
        </Match>
        <Match when={category() === "platforms"}><PlatformSettings /></Match>
        <Match when={category() === "sources"}><SourceSettings /></Match>
        <Match when={category() === "firmware"}><KeySettings kind="firmware" /></Match>
        <Match when={category() === "keys"}><KeySettings kind="keys" /></Match>
        <Match when={category() === "plugins"}>
          <PluginSettings manage={() => setManaging(true)} />
        </Match>
      </Switch>
    </SettingsLayout>
  </Screen></Show>;
}
