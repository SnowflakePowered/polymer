import type { RecentGame } from "../../app/models";
import { useShell } from "../../app/shell-context";
import { ActionDialog } from "../../ui";

export function GameContextMenu(props: { game: RecentGame; onClose(): void }) {
  const shell = useShell();
  const find = async () => {
    const launchable = await window.Polymer.library.launchables.find(props.game.path);
    return launchable && window.Polymer.library.games.get(launchable.parentBinaryId ?? launchable.binaryId);
  };
  const rescrape = async () => {
    try {
      const game = await find();
      if (game) await window.Polymer.scraping.start(game.id);
    } catch (error) {
      shell.setModel(state => { state.error = `Could not rescrape ${props.game.name}: ${String(error)}`; });
    }
  };
  const remove = async () => {
    const selected = props.game;
    try {
      const game = await find();
      if (game) await window.Polymer.library.games.delete(game.id);
      const paths = new Set(game?.launchables.map(item => item.uri) ?? [selected.path]);
      shell.setModel(state => {
        state.recent = state.recent.filter(entry => !paths.has(entry.path));
        state.libraryGames = state.libraryGames.filter(entry => !paths.has(entry.path));
      });
    } catch (error) {
      shell.setModel(state => { state.error = `Could not delete ${selected.name}: ${String(error)}`; });
    }
  };
  return <ActionDialog open title={props.game.name} description={window.Polymer.machine(props.game.platform)?.name ?? props.game.platform} onClose={props.onClose}
    actions={[{ label: "Rescrape", run: () => void rescrape() }, { label: "Delete game", danger: true, run: () => void remove() }]} />;
}
