import { useSystemKeyboard } from "@polymer-fe/solid/settings";
import { Match, Switch, createSignal } from "solid-js";
import { css } from "../../../styled-system/css";
import { Screen, ScreenHeader, MasterDetail, CategoryNavigation, Section, SettingRow, Select, Toggle, Icon, ActionRow, useNavigation } from "../../ui";
import { useShell } from "../../app/shell-context";
import { KeySettings } from "./KeySettings";
import { PlatformSettings } from "./PlatformSettings";
import { PluginSettings } from "./PluginSettings";
import { SourceSettings } from "./SourceSettings";

const shellLayout = css({ display: "flex", minWidth: "0", flex: "1" });
const screen = css({ minWidth: "0", flex: "1" });
const headerIcon = css({ width: "2.4rem", height: "2.4rem", flex: "none" });

export function SettingsPage() {
  const shell = useShell();
  const keyboard = useSystemKeyboard(error => shell.setModel("error", String(error)));
  const navigation = useNavigation();
  const [category, setCategory] = createSignal("themes");
  let panel!: HTMLElement;
  return <div class={shellLayout}><Screen class={screen} hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]} onAction={action => { if (action.type !== "back") return false; shell.leavePage(); return true; }}>
    <ScreenHeader title="Settings" icon={<Icon name="settings" class={headerIcon} strokeWidth={1.4} />} />
    <MasterDetail navigation={<CategoryNavigation label="Settings categories" value={category()} items={[{ value: "themes", label: "Appearance" }, { value: "platforms", label: "Platforms" }, { value: "sources", label: "Library folders" }, { value: "firmware", label: "Firmware" }, { value: "keys", label: "Keys" }, { value: "plugins", label: "Plugins" }]} onValueChange={setCategory} onEnter={() => navigation.items(panel)[0]?.focus()} />}>
      <section ref={panel}>
        <Switch>
          <Match when={category() === "themes"}>
            <Section title="Appearance">
              <SettingRow><Toggle label="System keyboard" checked={keyboard.enabled()} onCheckedChange={keyboard.change} /></SettingRow>
              <SettingRow>
                <Toggle label="Dark mode" checked={shell.model.colorMode === "dark"} onCheckedChange={checked => shell.setModel("colorMode", checked ? "dark" : "light")} />
              </SettingRow>
              <SettingRow>
                <Select label="Cursor style" value={shell.model.cursorStyle} items={[{ value: "switch1", label: "Switch 1" }, { value: "switch2", label: "Switch 2" }]}
                  onValueChange={value => { if (value) shell.setModel("cursorStyle", value); }} />
              </SettingRow>
              <SettingRow>
                <Toggle label="Moire background" checked={shell.model.moireBackground} onCheckedChange={checked => shell.setModel("moireBackground", checked)} />
              </SettingRow>
              <ActionRow next onClick={() => void window.Polymer.plugin.pickTheme().catch(error => console.warn("horizon: switch theme", error))}>Switch Polymer theme</ActionRow>
            </Section>
          </Match>
          <Match when={category() === "platforms"}><PlatformSettings /></Match>
          <Match when={category() === "sources"}><SourceSettings /></Match>
          <Match when={category() === "firmware"}><KeySettings kind="firmware" /></Match>
          <Match when={category() === "keys"}><KeySettings kind="keys" /></Match>
          <Match when={category() === "plugins"}>
            <PluginSettings />
          </Match>
        </Switch>
      </section>
    </MasterDetail>
  </Screen></div>;
}
