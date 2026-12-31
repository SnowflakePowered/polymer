import { For, Show, createMemo, createSignal } from "solid-js";
import type { EmulatorConfiguration, PackageConfiguration } from "@polymer-fe/frontend";
import { emulatorName } from "@polymer-fe/frontend/emulators";
import { createResource } from "@polymer-fe/solid/state";
import { useAchievements } from "@polymer-fe/solid/achievements";
import { Select, SettingRow } from "../../ui";
import { SettingsLayout } from "../settings/SettingsLayout";
import { useShell } from "../../app/shell-context";
import { OptionControl } from "./OptionControl";
import { ControllerSection } from "./ControllerSection";
import { GameSaveProfiles } from "./game-save-profiles";
import { SaveProfileSection } from "./SaveProfileSection";
import "./SettingsSection.css";

export function SettingsSection(props: {
  game: PackageConfiguration;
  emulator: EmulatorConfiguration;
  selectEmulator(value: string | null): void;
  updateEmulator(change: (emulator: EmulatorConfiguration) => void): void;
  updateConfiguration(group: string, option: string, value: boolean | number | string | null): void;
}) {
  const shell = useShell();
  const achievements = useAchievements(() => shell.model.launcher.kind === "details" ? shell.model.launcher.path : false);
  const [selected, setSelected] = createSignal("emulation");
  const [source] = createResource(
    () => shell.model.launchableId ? { platform: props.game.platform, id: shell.model.launchableId } : null,
    ({ platform, id }) => GameSaveProfiles.forGame(platform, id),
  );
  const saves = () => source.state === "ready" ? source() : undefined;
  const categories = createMemo(() => [
    { key: "emulation", title: "Emulation" },
    ...(saves() ? [{ key: "saves", title: "Save Profile" }] : []),
    { key: "controllers", title: "Controller topology" },
    ...(props.emulator.configuration?.groups || []).map((group) => ({ key: `configuration:${group.key}`, title: group.title })),
    ...(achievements() && !props.emulator.configuration?.groups.some((group) => group.key === "achievements") ? [{ key: "achievements", title: "Achievements" }] : []),
  ]);
  const platformDefault = () => props.game.candidates.find((item) => item.id === props.game.platformEmulator)?.id ?? props.game.candidates[0]?.id;
  const active = () => categories().find((category) => category.key === selected()) || categories()[0];
  const group = () => props.emulator.configuration?.groups.find((item) => `configuration:${item.key}` === active().key);

  return <SettingsLayout label="Game settings categories" value={active().key} items={categories().map(item => ({ value: item.key, label: item.title }))} onValueChange={setSelected}>
    <Show when={active().key !== "saves"}><h2>{active().title}</h2></Show>
    <Show when={active().key === "saves" && saves()}>{source => <SaveProfileSection source={source()} />}</Show>
    <Show when={active().key === "emulation"}>
      <SettingRow>
        <Select label="Emulator" value={props.game.gameEmulator ?? ""} items={[{ value: "", label: `Platform default (${emulatorName(platformDefault())})` }, ...props.game.candidates.map((item) => ({ value: item.id, label: emulatorName(item.id) }))]} onValueChange={value => props.selectEmulator(value || null)} />
      </SettingRow>
    </Show>
    <Show when={active().key === "controllers"}>
      <ControllerSection emulator={props.emulator} update={props.updateEmulator} />
    </Show>
    <Show when={group()?.description}><p class="horizon-settings-description">{group()?.description}</p></Show>
    <For each={group()?.options}>{(option) => <SettingRow>
      <OptionControl
        option={option}
        value={props.emulator.userConfiguration?.[group()?.key ?? ""]?.[option.key] ?? option.default}
        onChange={(value) => { const current = group(); if (current) props.updateConfiguration(current.key, option.key, value); }}
      />
    </SettingRow>}</For>
    <Show when={(active().key === "achievements" || active().key === "configuration:achievements") && achievements()}>{set => <>
      <p class="horizon-settings-description">{set().completion.unlocked} of {set().completion.total} earned</p>
      <For each={set().achievements}>{achievement => <div class="horizon-achievement" tabindex={0} data-select-ring>
        <img src={achievement.unlocked ? achievement.badgeUrl : achievement.badgeLockedUrl} alt="" />
        <span>
          <strong>{achievement.title}</strong>
          <small>{achievement.description}</small>
          <Show when={achievement.unlocked}>{unlocked => <small>Earned {new Date(unlocked().at).toLocaleDateString()} <Show when={unlocked().hardcore}><span class="hz-badge">Hardcore</span></Show></small>}</Show>
        </span>
        <span class="hz-badge">{achievement.points} pts</span>
      </div>}</For>
    </>}</Show>
  </SettingsLayout>;
}
