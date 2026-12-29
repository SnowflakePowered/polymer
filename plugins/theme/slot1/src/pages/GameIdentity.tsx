import { createSignal } from "solid-js";
import { useShell } from "../app/shell";
import { CartStage } from "../ui/cart";
import { Icon } from "../ui/controls";

export function GameIdentity(props: { path: string; name: string }) {
  const shell = useShell();
  const favorite = () => shell.state.favorites.some(item => item.paths.includes(props.path));
  const [busy, setBusy] = createSignal(false);
  const toggle = async (flag: "user.favorite" | "user.hidden") => {
    if (busy()) return;
    setBusy(true);
    try {
      const record = await shell.inspectedGame();
      await shell.setFlag(record.id, flag, flag === "user.hidden" || !favorite());
    } catch (error) {
      shell.fail(error);
    } finally {
      setBusy(false);
    }
  };
  const rename = (name: string) => CartStage.setLook(props.path, { ...CartStage.look(props.path), name: name && name !== props.name ? name : undefined });
  return <div class="sk-identity">
    <label for="sk-name" class="sk-slider-label">Display Name</label>
    <div class="sk-name-row">
      <input id="sk-name" aria-label="Display Name" value={CartStage.look(props.path)?.name ?? props.name}
        onChange={event => rename(event.currentTarget.value.trim())} />
      <button type="button" aria-label="Reset display name" onClick={() => rename("")}><Icon name="refresh" color="#ef4b57" /></button>
      <button type="button" data-autofocus aria-label="Favourite" aria-pressed={favorite() ? "true" : "false"} onClick={() => void toggle("user.favorite")}><Icon name="star" /></button>
      <button type="button" aria-label="Hide" onClick={() => void toggle("user.hidden")}><Icon name="hide" /></button>
    </div>
  </div>;
}
