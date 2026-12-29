import { For, Show, createSignal } from "solid-js";
import { useShell } from "../app/shell";
import { ActionButton, CloseButton, Dialog, Icon } from "../ui/controls";
import { Balloon } from "../ui/balloon";
import { useItem } from "../ui/bubble";
import { APPLICATIONS, HomeLayout } from "../home/layout";
import { WALLPAPERS, WaveSwatch } from "../home/wallpaper";
import { PagePicture } from "../home/picture";

export function WallpaperDialog(props: { page: number; onClose(): void }) {
  const shell = useShell(), layout = shell.home.layout;
  const page = () => layout.state.pages[props.page];
  const current = () => shell.themes.page(props.page, page()?.overrideFor)?.image ?? page()?.wallpaper;
  const picture = () => { const chosen = current(); return PagePicture.is(chosen) ? chosen : undefined; };
  const choose = () => void PagePicture.choose(layout.state.pages.map(page => page.wallpaper)).then(chosen => {
    if (!chosen) return;
    layout.setWallpaper(props.page, chosen, shell.themes.active()?.id);
    props.onClose();
  }).catch(shell.fail);
  return <Dialog open title="Choose the background for the page." class="ob-wallpapers" onClose={props.onClose}>
    <CloseButton onClick={props.onClose} />
    <div class="ob-swatches"><button type="button" class="ob-swatch ob-swatch-picture" aria-label="Choose a picture" data-autofocus={picture() ? true : undefined} onClick={choose}>
      <Show when={picture()} fallback={<Icon name="folder" />}>{chosen => <><img src={PagePicture.url(chosen())} alt="" /><Icon name="check" /></>}</Show>
    </button>
    <Show when={shell.themes.page(props.page)?.image}>{src => <button type="button" class="ob-swatch" aria-label="Theme background" data-autofocus={src() === current() || undefined}
      onClick={() => { layout.setWallpaper(props.page, page().wallpaper); props.onClose(); }}><img src={src()} alt="" /><Show when={src() === current()}><Icon name="check" /></Show></button>}</Show>
    <For each={WALLPAPERS}>{item => <button type="button" class="ob-swatch" aria-label={item.name} data-autofocus={item.id === current() || undefined}
      onClick={() => { layout.setWallpaper(props.page, item.id, shell.themes.active()?.id); props.onClose(); }}><WaveSwatch wallpaper={item} /><Show when={item.id === current()}><Icon name="check" /></Show></button>}</For></div>
  </Dialog>;
}

export function BubbleMenu(props: { item: string; onClose(): void; onOpen(item: string): void; onRename(folder: string): void }) {
  const shell = useShell(), home = shell.home, { game, name, image } = useItem(() => props.item), item = props.item;
  const placed = home.layout.find(item);
  const drawer = home.folder() === APPLICATIONS;
  const place = drawer ? { container: APPLICATIONS, slot: home.layout.slots(APPLICATIONS).indexOf(item) } : placed;
  if (!place || place.slot < 0) return null;
  const { at, reach } = home.options(place);
  const act = (label: string, run: () => void) => ({ label, run: () => { props.onClose(); run(); } });
  const app = home.layout.application(item);
  const info = act("App info", () => { if (app) void window.Polymer.android?.showAppInfo(app).catch(shell.fail); });
  const remove = act("Remove shortcut", () => {
    home.layout.unpin(item);
    if (!drawer && home.folder() && !home.layout.state.folders[place.container]) home.enter(null);
  });
  if (drawer) {
    const add = act("Add to Home", () => {
      home.layout.pin(item);
      const target = home.layout.find(item);
      if (!target) return;
      home.enter(null);
      home.go(home.pages.findIndex(page => page.id === target.container));
    });
    return <Balloon title={name()} at={at} reach={reach} onClose={props.onClose} items={[placed ? remove : add, info]} />;
  }
  const eject = () => { home.layout.eject(item); if (!home.layout.state.folders[home.folder() ?? ""]) home.enter(null); };
  const folder = HomeLayout.isFolder(item) ? { label: "Rename folder", run: () => props.onRename(item) }
    : HomeLayout.isFolder(place.container) ? act("Move out of folder", eject)
    : { label: "Create folder", run: () => props.onRename(home.layout.wrap(place, "New folder")) };
  const [confirming, setConfirming] = createSignal(false);
  const refresh = act("Refresh metadata", () => void shell.refreshMetadata(item).catch(shell.fail));
  const removeGame = act("Remove", () => void shell.removeGame(item).catch(shell.fail));
  return <Show when={confirming()} fallback={
    <Balloon title={name()} at={at} reach={reach} onClose={props.onClose}
      items={[act("Open", () => { home.edit(false); props.onOpen(item); }), act("Move", () => home.carry(item)), ...(item === APPLICATIONS ? [] : [folder]),
        ...(app ? [info, remove] : []),
        ...(game() ? [refresh, { label: removeGame.label, run: () => setConfirming(true), danger: true }] : [])]} />
  }>
    <Dialog open title={name()} icon={image()} class="ob-remove-game" onClose={props.onClose} buttons={<>
      <ActionButton action="back" label="Cancel" focusable data-autofocus onClick={props.onClose} />
      <ActionButton label="OK" focusable onClick={removeGame.run} />
    </>}>
      <p>Remove this game from your library?<br />The icon will be removed from Home. The game files will stay on your device.</p>
    </Dialog>
  </Show>;
}

export function FolderName(props: { folder: string; onClose(): void }) {
  const layout = useShell().home.layout;
  const [name, setName] = createSignal(layout.state.folders[props.folder]?.name ?? "");
  const save = () => { if (name().trim()) layout.rename(props.folder, name().trim()); props.onClose(); };
  return <Dialog open title="Folder name" onClose={props.onClose} buttons={<>
    <ActionButton label="Cancel" focusable onClick={props.onClose} />
    <ActionButton tone="cyan" label="OK" focusable onClick={save} />
  </>}>
    <input class="ob-input" type="text" aria-label="Folder name" maxlength={32} data-autofocus="" value={name()} onInput={event => setName(event.currentTarget.value)} onKeyDown={event => { if (event.key === "Enter") save(); }} />
  </Dialog>;
}
