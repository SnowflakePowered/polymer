import { For, Show } from "solid-js";
import { usePlatformConfigurations } from "@polymer-fe/solid/settings";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { Section, Select, SettingRow } from "../../ui";
import { useShell } from "../../app/shell-context";

export function PlatformSettings() {
  const shell = useShell();
  const { platforms, choose: update } = usePlatformConfigurations(error => shell.setModel("error", error instanceof Error ? error.message : String(error)));
  return <Section title="Platforms" description="Choose the emulator each platform uses. A game can still choose its own emulator in Game Settings.">
    <Show when={platforms()} fallback={<p role="status">Loading…</p>}>
      <For each={platforms()}>{(platform) => <SettingRow>
        <Select
          label={window.Polymer.machine(platform.platform)?.name ?? platform.platform}
          value={platform.settings.emulator ?? ""}
          items={[{ value: "", label: `Automatic (${emulatorName(platform.emulators[0])})` }, ...platform.emulators.map((emulator) => ({ value: emulator, label: emulatorName(emulator) }))]}
          onValueChange={(value) => update(platform, value || null)}
        />
      </SettingRow>}</For>
    </Show>
  </Section>;
}
