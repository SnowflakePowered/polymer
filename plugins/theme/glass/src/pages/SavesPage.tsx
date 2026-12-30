import { For, Show, createMemo, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import { platformName } from "@polymer-fe/frontend/platform";
import { BatteryProfile, SaveLibrary, type SaveEntry } from "@polymer-fe/frontend/saves";
import { useShell } from "../app/shell";
import { Button, Picker, Row, Sheet } from "../ui/controls";
import { Keyboard } from "./game/TextPrompt";

export function SavesPage() {
  const shell = useShell();
  const [volumes, { refetch }] = createResource(() => SaveLibrary.volumes());
  const [system, setSystem] = createSignal("");
  const [selected, setSelected] = createSignal("");
  const [adding, setAdding] = createSignal(false);
  const [entry, setEntry] = createSignal<SaveEntry>();
  const platforms = () => [...new Set(volumes()?.map(v => v.platform))];
  const platform = () => system() || platforms()[0];
  const profiles = createMemo(() => volumes()?.filter(v => v.platform === platform()) ?? []);
  const profile = createMemo(() => profiles().find(v => v.id === selected()) ?? profiles().find(v => v.kind === "battery" && v.active) ?? profiles()[0]);
  const [saves, { refetch: reload }] = createResource(profile, volume => SaveLibrary.entries([volume]));
  const [history] = createResource(entry, item => SaveLibrary.history(item.volume, item.save.id));
  const select = async (id: string) => {
    const volume = profiles().find(v => v.id === id);
    if (volume?.kind === "battery") await BatteryProfile.select(volume);
    setSelected(id);
  };
  const create = async (name: string) => {
    const created = await BatteryProfile.create(platform(), name);
    await refetch();
    setSelected(created.id);
  };
  return <Show when={profile()} fallback={<Row icon="save" label={volumes.loading ? "Loading saves…" : "No save data"} />}>
    <Picker label="System" value={platform()} options={platforms().map(value => ({ value, label: platformName(value) }))} onChange={setSystem} />
    <Picker label="Profile" value={profile().id} options={profiles().map(v => ({ value: v.id, label: SaveLibrary.profileName(v) }))} onChange={id => void select(id).catch(shell.fail)} />
    <Show when={profile().kind === "battery"}>
      <Row label="Battery saves"><Button label="Add profile" onClick={() => setAdding(true)} /></Row>
      <Show when={adding()}><Keyboard request={{ id: 0, kind: "keyboard", title: "New profile", text: "Profile name", initialText: "", maxLength: 32, error: null, buttons: [] }}
        onFinish={(result, name) => { setAdding(false); if (result === "submit") void create(name).catch(shell.fail); }} /></Show>
    </Show>
    <For each={!saves.loading && saves()} fallback={<Row label={saves.loading ? "Loading saves…" : "No saves yet"} />}>{item =>
      <Row icon="save" label={item.save.title}><Button label="Checkpoints" onClick={() => setEntry(item)} /></Row>
    }</For>
    <Sheet open={!!entry()} title="Checkpoints" onClose={() => setEntry(undefined)} buttons={<Button label="Done" onClick={() => setEntry(undefined)} />}>
      <For each={!history.loading && history()}>{(commit, index) => <Row label={new Date(commit.timestamp).toLocaleString()}>
        <Show when={index() > 0} fallback={<span class="gl-value">Current</span>}>
          <Button label="Restore" onClick={() => {
            const item = entry()!;
            void item.volume.saves.restore(item.save.id, commit.id).then(() => { setEntry(undefined); void reload(); }, shell.fail);
          }} />
        </Show>
      </Row>}</For>
    </Sheet>
  </Show>;
}
