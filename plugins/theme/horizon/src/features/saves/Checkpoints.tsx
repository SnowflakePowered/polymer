import { Show, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/solid2";
import { SaveLibrary, SAVE_OPERATIONS, type SaveEntry } from "@polymer-fe/frontend/saves";
import { ActionGroup, Button, ConfirmDialog, DetailList, ErrorState, ScreenHeader, Spinner } from "../../ui";
import { SettingsLayout } from "../settings/SettingsLayout";
import { ManagementIcon } from "../storage/ManagementRow";

export const saveSize = (length: number) => `${Math.max(1, Math.ceil(length / 1024)).toLocaleString()} KB`;
export const saveTime = (timestamp: string) => new Date(timestamp).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

export function Checkpoints(props: {
  entry: SaveEntry; pending: boolean; profile: string;
  onFork(): void; onDelete(): void; onRestore(commit: string): Promise<boolean>;
}) {
  const [history, { refetch }] = createResource(() => SaveLibrary.history(props.entry.volume, props.entry.save.id));
  const [chosenId, setChosenId] = createSignal("");
  const [confirming, setConfirming] = createSignal(false);
  const commits = () => history.error ? [] : history() ?? [];
  const chosen = () => commits().find(commit => commit.id === chosenId()) ?? commits()[0];
  const save = () => props.entry.save;
  const restore = async () => {
    const commit = chosen();
    if (!commit || commit === commits()[0]) return;
    if (await props.onRestore(commit.id)) {
      setChosenId("");
      await refetch();
    }
    setConfirming(false);
  };
  return <>
    <ScreenHeader title={save().title} icon={<ManagementIcon src={save().icon} fallback="saves" />} />
    <Show when={!history.loading || history.error || commits().length} fallback={<Spinner label="Loading checkpoints" />}>
      <SettingsLayout label="Checkpoints" autoFocus value={chosen()?.id ?? ""} onValueChange={setChosenId}
        items={commits().length ? commits().map((commit, index) => ({
          value: commit.id, label: index === 0 ? "Current save" : SAVE_OPERATIONS[commit.operation],
          description: saveTime(commit.timestamp),
        })) : [{ value: "", label: "Current save" }]}>
        <Show when={history.error}><ErrorState message={String(history.error)} /></Show>
        <Show when={chosen()?.screenshot}>{src => <img class="horizon-management-preview" src={src()} alt="Checkpoint preview" />}</Show>
        <Show when={save().description}><p>{save().description}</p></Show>
        <DetailList items={[
          { label: "Profile", value: props.profile },
          { label: "Size", value: saveSize(save().byteLength) },
          ...save().blocks === null ? [] : [{ label: "Blocks", value: save().blocks!.toLocaleString() }],
          { label: "Modified", value: saveTime(save().modified) },
          { label: "Checkpoints", value: (history.error ? save().versions : commits().length).toLocaleString() },
        ]} />
        <ActionGroup>
          <Button disabled={props.pending || !chosen() || chosen() === commits()[0]} onClick={() => setConfirming(true)}>Restore Checkpoint</Button>
          <Show when={props.entry.volume.kind !== "battery"}><Button disabled={props.pending} onClick={props.onFork}>Copy to Profile</Button></Show>
          <Button appearance="danger" disabled={props.pending} onClick={props.onDelete}>Delete Save</Button>
        </ActionGroup>
      </SettingsLayout>
    </Show>
    <ConfirmDialog open={confirming()} pending={props.pending} title="Restore checkpoint?"
      description={`${save().title} is replaced with the checkpoint from ${chosen() ? saveTime(chosen()!.timestamp) : ""}. The current save is kept as a checkpoint.`}
      confirmLabel="Restore Checkpoint" onClose={() => setConfirming(false)} onConfirm={() => void restore()} />
  </>;
}
