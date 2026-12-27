import { Show } from "solid-js";
import type { Notification } from "./notification-context";
import { Progress, Toast } from "../../ui";
export function ProgressToast(props: { notification: Notification; onDismiss(): void }) {
  const item = () => props.notification;
  const percent = () => item().total !== undefined && item().total! > 0 && item().completed !== undefined ? Math.max(0, Math.min(100, Math.round(item().completed! / item().total! * 100))) : undefined;
  return <Toast title={item().title} message={item().message} icon={item().icon} symbol={item().id === "controller" ? "gamepad" : undefined} error={item().state === "error"} onDismiss={props.onDismiss}>
    <Show when={item().state === "running"}>
      <div class="horizon-toast-progress">
        <Progress label={item().title} completed={item().completed} total={item().total} />
        <Show when={percent() !== undefined}><span>{percent()}%</span></Show>
      </div>
    </Show>
  </Toast>;
}
