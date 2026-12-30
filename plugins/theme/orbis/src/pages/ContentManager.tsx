import { For, Show, createEffect, createMemo, createSignal, untrack } from "solid-js";
import { useSearchParams } from "@solidjs/router";
import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { formatBytes } from "@polymer-fe/frontend/format";
import { BatteryProfile, SaveLibrary } from "@polymer-fe/frontend/saves";
import { createResource } from "@polymer-fe/solid/state";
import { useNandStorage } from "@polymer-fe/solid/storage";
import { platformName, useShell } from "../app/shell";
import { Busy } from "../ui/busy";
import { ActionButton, Row } from "../ui/controls";
import { KeyboardPrompt } from "./game/Keyboard";
import { Pages, StackPage, type Detail } from "../ui/stack";
import { SavesSection } from "./SavesSection";
import { StorageSection } from "./StorageSection";
import "./content.css";

type Size = number | null | undefined;
type Volume = ConsoleStorageVolume | BatteryProfile;

function total(values: Size[]): Size {
  if (values.includes(null)) return null;
  if (values.includes(undefined)) return undefined;
  return values.reduce<number>((sum, size) => sum + size!, 0);
}

function Amount(props: { bytes: Size }) {
  return <span class="ob-content-size"><Show when={props.bytes !== undefined} fallback={<Busy />}>
    {props.bytes === null ? "—" : formatBytes(props.bytes!)}
  </Show></span>;
}

function Item(props: { label: string; bytes: Size; color?: string; open(): void }) {
  return <button type="button" class="ob-row ob-content-item" tabindex={0} onClick={props.open}>
    <span class="ob-content-marker" style={{ background: props.color }} />
    <span class="ob-row-text"><span>{props.label}</span></span>
    <Amount bytes={props.bytes} />
  </button>;
}

export function ContentManager() {
  const shell = useShell();
  const [nandError, setNandError] = createSignal(false);
  const storage = useNandStorage(error => { setNandError(true); shell.fail(error); });
  const [query] = useSearchParams<{ platform?: string }>();
  const requested = untrack(() => query.platform);
  const [failed, setFailed] = createSignal<string[]>([]);
  createEffect(storage.volumes, volumes => {
    for (const volume of volumes ?? []) {
      if (!untrack(() => storage.inspection(volume.id))) void storage.inspect(volume).then(result => {
        if (!result) setFailed(ids => [...ids, volume.id]);
      });
    }
  });
  const [profiles, { refetch: reload }] = createResource(() => SaveLibrary.volumes());
  const [saves, { refetch }] = createResource(profiles, async volumes => {
    const items = await Promise.all(volumes.map(async volume => {
      try { return [volume.id, await SaveLibrary.entries([volume])] as const; }
      catch (error) { shell.fail(error); return [volume.id, null] as const; }
    }));
    return new Map(items);
  });
  const saveSystems = createMemo(() => [...new Set(profiles()?.map(volume => volume.platform))]);
  const nandSystems = createMemo(() => [...new Set([...storage.platforms(), ...(requested ? [requested] : [])])]);
  const size = (volume: Volume): Size => {
    if (volume.kind === "nand") {
      const info = storage.inspection(volume.id);
      return info ? total(info.artifacts.map(item => item.byteLength)) : failed().includes(volume.id) ? null : undefined;
    }
    const entries = saves()?.get(volume.id);
    return entries && total(entries.map(entry => entry.save.byteLength));
  };
  const volumes = (nand: boolean, platform?: string) =>
    (nand ? storage.volumes() : profiles())?.filter(volume => !platform || volume.platform === platform);
  const unavailable = (nand: boolean) => nand ? nandError() && !storage.volumes() : !!profiles.error;
  const bytes = (nand: boolean, platform?: string) => {
    const list = volumes(nand, platform);
    return list ? total(list.map(size)) : unavailable(nand) ? null : undefined;
  };
  const volumePage = (volume: Volume, title: string): Detail => ({
    id: volume.id, title, content: () => volume.kind === "nand"
      ? <Show when={size(volume) !== null} fallback={<Row icon="storage" label="Could not read this storage." />}>
          <StorageSection volume={volume} storage={storage} installs={storage.installsFor(volume.platform, volume.id)} bootstrap={storage.canBootstrap(volume.platform)} />
        </Show>
      : <Show when={saves()?.get(volume.id)} fallback={<Row icon="save" busy={saves.loading} label={saves.loading ? "Loading saves…" : "Could not read this profile."} />}>
          {entries => <SavesSection entries={entries()} profiles={profiles()?.filter(item => item.kind !== "battery").filter(item => item.platform === volume.platform) ?? []} refresh={refetch} />}
        </Show>,
  });
  const systemPage = (nand: boolean, platform: string): Detail => ({
    id: platform, title: platformName(platform), content: pages => {
      const list = createMemo(() => volumes(nand, platform));
      const [adding, setAdding] = createSignal(false);
      const active = () => list()?.find(item => item instanceof BatteryProfile && item.active);
      const open = async (volume: Volume, name: string) => {
        if (volume instanceof BatteryProfile && !volume.active) {
          await BatteryProfile.select(volume);
          await reload();
        }
        pages.onOpen(volumePage(volume, name));
      };
      return <Show when={list()} fallback={<Row busy label="Checking storage…" />}>
        <Show when={active()}>{profile =>
          <Row icon="save" label={`Playing as ${profile().label}`} caption="Battery saves">
            <ActionButton label="Add profile" focusable onClick={() => setAdding(true)} />
          </Row>
        }</Show>
        <Show when={adding()}><KeyboardPrompt request={{ id: 0, kind: "keyboard", title: "New profile", text: "Profile name", initialText: "", maxLength: 32, error: null, buttons: [] }}
          onFinish={(result, name) => {
            setAdding(false);
            if (result === "submit") void BatteryProfile.create(platform, name).then(async profile => {
              await reload();
              pages.onOpen(volumePage(profile, profile.label));
            }).catch(shell.fail);
          }} /></Show>
        <For each={list()} fallback={<Row icon="storage" label="Storage appears after the first installation." />}>{volume => {
          const name = volume.kind === "nand" ? volume.label || "Internal storage" : SaveLibrary.profileName(volume);
          const label = volume instanceof BatteryProfile ? `Battery saves · ${name}` : name;
          return <Item label={label} bytes={size(volume)} open={() => void open(volume, name).catch(shell.fail)} />;
        }}</For>
      </Show>;
    },
  });
  const category = (nand: boolean): Detail => ({
    id: nand ? "nand" : "saves", title: nand ? "NAND" : "Saved Data", content: pages =>
      <Show when={volumes(nand)} fallback={<Row busy={!unavailable(nand)} label={unavailable(nand) ? "Could not load storage." : "Checking storage…"} />}>
        <For each={nand ? nandSystems() : saveSystems()} fallback={<Row icon={nand ? "storage" : "save"} label={nand ? "No system storage yet." : "Saves appear here after you play a game."} />}>
          {platform => <Item label={platformName(platform)} bytes={bytes(nand, platform)} open={() => pages.onOpen(systemPage(nand, platform))} />}
        </For>
      </Show>,
  });
  const saved = createMemo(() => bytes(false)), installed = createMemo(() => bytes(true));
  const combined = createMemo(() => total([saved(), installed()]));
  const overview: Detail = {
    id: "content", title: "Manage Content on Memory Card", content: pages => <>
      <div class="ob-content-meter" aria-label="Total size of saves and installed titles">
        <div class="ob-content-track" style={{ background: combined() ? "#38a01e" : undefined }}>
          <Show when={combined()}>{count => <span style={{ width: `${100 * (saved() ?? 0) / count()}%` }} />}</Show>
        </div>
        <Amount bytes={combined()} />
      </div>
      <Item label="Saved Data" bytes={saved()} color="#0090ff" open={() => pages.onOpen(category(false))} />
      <Item label="NAND" bytes={installed()} color="#38a01e" open={() => pages.onOpen(category(true))} />
    </>,
  };
  const pages = new Pages(overview, ...(requested ? [category(true), systemPage(true, requested)] : []));
  return <StackPage class="ob-settings ob-content" pages={pages} />;
}
